//! A phone library and a desktop library hand recordings over the loopback network.

use super::{
    Control, PATIENCE, Place, Receiver, Sender, Stop,
    beacon::Beacon,
    link,
    network::{self, Network},
};
use crate::{
    LibraryService, LocalTrainer,
    store_tests::Fixture,
    training::{Foreground, run_next},
};
use rustls::{ClientConnection, ServerConnection};
use seamone_asr::FakeTranscriber;
use seamone_core::{
    nearby::{Message, Offer, ReceiveStep, SendStatus, SendStep, Visit},
    playback,
    review::{Action, EligibleExample, RecordingInfo, Request, Segment, Verdict},
    speech::{Language, LanguageChoice},
};
use std::{
    fs,
    io::Read,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::PathBuf,
    sync::{
        Barrier,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const TEXT: &str = "네 안녕하세요";

struct Room {
    fixture: Fixture,
    phone: LibraryService,
    desktop: LibraryService,
    recording: RecordingInfo,
}

fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(value) = look() {
            return value;
        }
        assert!(Instant::now() < deadline, "waited too long for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// The system may give the free TCP port's number to another program's UDP socket.
fn open_door(desktop: &LibraryService) -> u16 {
    wait_for("a free port", || desktop.start_receiving().ok());
    desktop.receiver.port().unwrap()
}

impl Room {
    fn new() -> Self {
        let fixture = Fixture::new();
        let (store, segment) = fixture.transcribed();
        let phone = LibraryService::new(store);
        let desktop = LibraryService::open(&fixture.root.join("desktop")).unwrap();
        let recording = phone
            .store()
            .unwrap()
            .recording(&segment.recording_id)
            .unwrap();
        Self {
            fixture,
            phone,
            desktop,
            recording,
        }
    }

    /// Finds the desktop the way a phone does and starts a transfer.
    fn meet(&mut self) -> SendStatus {
        let port = open_door(&self.desktop);
        self.phone.sender = Sender::new(Place::loopback(port));
        let before = self.visitor();
        let started = self.start();
        self.wait_for_another_visitor(before.as_deref());
        started
    }

    fn visitor(&self) -> Option<String> {
        Some(self.desktop.receive_status()?.visit?.session)
    }

    /// The last visit stays on the screen until the desktop has the next one's digits.
    fn wait_for_another_visitor(&self, before: Option<&str>) {
        wait_for("another visitor", || {
            self.visitor()
                .filter(|session| Some(session.as_str()) != before)
        });
    }

    fn start(&self) -> SendStatus {
        let found = self.phone.find_desktops().unwrap();
        assert_eq!(found.len(), 1);
        self.phone
            .start_handoff(&found[0].id, &self.recording.id, self.recording.revision)
            .unwrap()
    }

    fn sent(&self, what: &str, wanted: impl Fn(&SendStep) -> bool) -> SendStep {
        wait_for(what, || {
            let step = self.phone.handoff_status().unwrap().step;
            assert!(wanted(&step) || !step.is_over(), "{what}: {step:?}");
            wanted(&step).then_some(step)
        })
    }

    fn visit(&self, what: &str, wanted: impl Fn(&ReceiveStep) -> bool) -> Visit {
        wait_for(what, || {
            let visit = self.desktop.receive_status().unwrap().visit?;
            assert!(
                wanted(&visit.step) || !visit.step.is_over(),
                "{what}: {:?}",
                visit.step
            );
            wanted(&visit.step).then_some(visit)
        })
    }

    /// Compares the digits on both screens and lets the phone name the recording.
    fn compare(&self) -> Visit {
        let SendStep::Comparing { code } =
            self.sent("digits", |step| matches!(step, SendStep::Comparing { .. }))
        else {
            unreachable!()
        };
        let visit = self.visit("the same digits", |step| {
            matches!(step, ReceiveStep::Comparing { .. })
        });
        assert_eq!(visit.step, ReceiveStep::Comparing { code: code.clone() });
        let session = self.phone.handoff_status().unwrap().session;
        self.phone.confirm_handoff(&session).unwrap();
        let offered = self.visit("an offer", |step| {
            matches!(step, ReceiveStep::Offered { .. })
        });
        assert_eq!(
            offered.step,
            ReceiveStep::Offered {
                code,
                title: self.recording.name.clone(),
                samples: self.recording.samples,
                lines: 1,
            }
        );
        offered
    }

    fn accept(&self) -> RecordingInfo {
        let visit = self.compare();
        self.desktop.answer_handoff(&visit.session, true).unwrap();
        self.sent("a receipt", |step| *step == SendStep::Saved);
        let saved = self.visit("a saved recording", |step| {
            matches!(step, ReceiveStep::Saved { .. })
        });
        let ReceiveStep::Saved { recording } = saved.step else {
            unreachable!()
        };
        recording
    }

    fn desktop_failure(&self) -> String {
        let visit = self.visit("a failure", |step| {
            matches!(step, ReceiveStep::Failed { .. })
        });
        let ReceiveStep::Failed { reason } = visit.step else {
            unreachable!()
        };
        reason
    }

    fn phone_failure(&self) -> String {
        let SendStep::Failed { reason } =
            self.sent("a failure", |step| matches!(step, SendStep::Failed { .. }))
        else {
            unreachable!()
        };
        reason
    }

    fn kept_audio(&self) -> PathBuf {
        self.fixture.root.join("desktop/audio")
    }

    fn assert_desktop_is_empty(&self) {
        assert_eq!(self.desktop.library().unwrap().recordings, []);
        assert_eq!(fs::read_dir(self.kept_audio()).unwrap().count(), 0);
    }

    fn bundle(&self) -> (Offer, Vec<u8>) {
        let mut stream = self
            .phone
            .handoff_bundle(&self.recording.id, self.recording.revision)
            .unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len() as u64, stream.content_length());
        (stream.offer(), bytes)
    }

    /// Plays a phone that offers one thing and then sends whatever the test wants.
    fn act_as_phone(&self, offer: &Offer) -> (link::Link<ClientConnection>, Control) {
        let port = open_door(&self.desktop);
        let control = Control::new(PATIENCE);
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let before = self.visitor();
        let (mut link, _) = wait_for("a free desk", || {
            link::call(address, "휴대폰".into(), &control).ok()
        });
        self.wait_for_another_visitor(before.as_deref());
        link.send(&Message::Offer(offer.clone()), &control).unwrap();
        (link, control)
    }

    fn act_as_accepted_phone(&self, offer: &Offer) -> (link::Link<ClientConnection>, Control) {
        let (mut link, control) = self.act_as_phone(offer);
        let visit = self.visit("an offer", |step| {
            matches!(step, ReceiveStep::Offered { .. })
        });
        self.desktop.answer_handoff(&visit.session, true).unwrap();
        let answer = link.receive(&control, PATIENCE).unwrap();
        assert_eq!(answer, Message::Answer { accepted: true });
        (link, control)
    }

    /// Plays a phone whose whole recording the desktop has checked and not kept yet.
    fn act_as_checked_phone(&self) -> (link::Link<ClientConnection>, Control) {
        let (offer, bytes) = self.bundle();
        let (mut link, control) = self.act_as_accepted_phone(&offer);
        link.write_all(&bytes, &control).unwrap();
        link.flush(&control).unwrap();
        assert_eq!(link.receive(&control, PATIENCE).unwrap(), Message::Ready);
        (link, control)
    }

    /// Plays a desktop that has taken in the phone's whole recording and said nothing about it yet.
    fn act_as_filled_desktop(&mut self) -> (SendStatus, link::Link<ServerConnection>, Control) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let place = Place::loopback(listener.local_addr().unwrap().port());
        let beacon = Beacon::open(place, place.port, "서재 맥".into()).unwrap();
        self.phone.sender = Sender::new(place);
        let searching = AtomicBool::new(true);
        let started = thread::scope(|scope| {
            scope.spawn(|| {
                while searching.load(Ordering::SeqCst) {
                    beacon.answer_one();
                }
            });
            let started = self.start();
            searching.store(false, Ordering::SeqCst);
            started
        });
        let control = Control::new(PATIENCE);
        let (socket, _) = listener.accept().unwrap();
        let config = link::server_config().unwrap();
        let (mut link, _, _) = link::answer(socket, config, &control).unwrap();
        self.sent("digits", |step| matches!(step, SendStep::Comparing { .. }));
        self.phone.confirm_handoff(&started.session).unwrap();
        let (offer, bytes) = self.bundle();
        assert_eq!(
            link.receive(&control, PATIENCE).unwrap(),
            Message::Offer(offer)
        );
        link.send(&Message::Answer { accepted: true }, &control)
            .unwrap();
        let mut arrived = 0;
        while arrived < bytes.len() {
            arrived += link
                .read(&mut vec![0; bytes.len() - arrived], &control)
                .unwrap();
        }
        (started, link, control)
    }
}

/// A network that neither this machine's loopback nor a real device belongs to.
fn elsewhere() -> Vec<Network> {
    vec![Network::new(Ipv4Addr::new(192, 0, 2, 1), 24)]
}

fn listen_and_accept(library: &LibraryService, recording_id: &str) -> Segment {
    let line = library
        .segments(recording_id, 0)
        .unwrap()
        .segments
        .remove(0);
    let listened = library.playback(&line.id, line.revision).unwrap();
    library
        .control_playback(&listened.session, playback::Action::Play)
        .unwrap();
    library.listening.finish(&listened.session).unwrap();
    let judged = Request {
        event_id: "judged".into(),
        segment_id: line.id,
        expected_revision: line.revision,
        action: Action::Judge {
            verdict: Verdict::Yes,
        },
    };
    library.review(&judged, Some(&listened.session)).unwrap()
}

#[derive(Default)]
struct Studied(Vec<(String, Language, usize)>);

impl LocalTrainer for Studied {
    fn train(&mut self, example: &EligibleExample, audio: &[f32]) -> Result<String, String> {
        let text = example.segment().text.clone();
        self.0.push((text, example.language().clone(), audio.len()));
        Ok("candidate".into())
    }
}

#[test]
fn a_received_transcript_trains_the_desktop_only_after_it_is_confirmed_there() {
    let mut room = Room::new();
    let spoken = room.phone.library().unwrap().recordings[0].language.clone();
    assert!(spoken.is_some());
    room.meet();
    let received = room.accept();
    assert_eq!(received.language, spoken);
    let foreground = Foreground::default();
    let mut studied = Studied::default();
    assert!(!run_next(&room.desktop.store, &foreground, &mut studied).unwrap());

    let confirmed = listen_and_accept(&room.desktop, &received.id);
    assert_eq!(room.desktop.library().unwrap().pending_training, 1);

    assert!(run_next(&room.desktop.store, &foreground, &mut studied).unwrap());
    let samples = usize::try_from(confirmed.range.end - confirmed.range.start).unwrap();
    assert_eq!(studied.0, [(TEXT.into(), spoken.unwrap(), samples)]);
    assert_eq!(room.desktop.library().unwrap().pending_training, 0);
}

#[test]
fn a_recording_checked_on_the_sending_side_arrives_unchecked_on_the_desktop() {
    let mut room = Room::new();
    let checked = listen_and_accept(&room.phone, &room.recording.id);
    assert!(checked.verified.is_some());
    assert_eq!(room.phone.library().unwrap().pending_training, 1);

    room.meet();
    let received = room.accept();

    assert_ne!(received.id, room.recording.id);
    assert_eq!(received.name, room.recording.name);
    assert_eq!(received.samples, room.recording.samples);
    let lines = room.desktop.segments(&received.id, 0).unwrap().segments;
    let [
        Segment {
            text,
            verdict,
            verified,
            ..
        },
    ] = lines.as_slice()
    else {
        panic!("one line was sent: {lines:?}");
    };
    assert_eq!(text, TEXT);
    assert!(verdict.is_none() && verified.is_none());
    let library = room.desktop.library().unwrap();
    assert_eq!(library.recordings, std::slice::from_ref(&received));
    assert_eq!(library.pending_training, 0);
    let sent = room
        .phone
        .store()
        .unwrap()
        .audio
        .path(&room.recording.id)
        .unwrap();
    let kept = room
        .desktop
        .store()
        .unwrap()
        .audio
        .path(&received.id)
        .unwrap();
    assert_eq!(fs::read(sent).unwrap(), fs::read(kept).unwrap());
}

#[test]
fn a_recording_without_a_transcript_can_be_transcribed_after_it_arrives() {
    let mut room = Room::new();
    let source = room.fixture.source.clone();
    room.recording = room.phone.import_path(&source, || true).unwrap();
    let (offer, bytes) = room.bundle();
    assert_eq!(offer.lines, 0);
    let (mut link, control) = room.act_as_accepted_phone(&offer);
    link.write_all(&bytes, &control).unwrap();
    link.flush(&control).unwrap();
    assert_eq!(link.receive(&control, PATIENCE).unwrap(), Message::Ready);
    link.send(&Message::Keep, &control).unwrap();
    let receipt = link.receive(&control, PATIENCE).unwrap();
    assert_eq!(receipt, Message::Receipt { saved: true });

    let received = room.desktop.library().unwrap().recordings.remove(0);
    let mut engine = FakeTranscriber::new().with_texts(vec![TEXT.into()]);
    let lines = room
        .desktop
        .store()
        .unwrap()
        .transcribe(
            &received.id,
            &mut engine,
            &LanguageChoice::Auto,
            "test",
            "fixture-v1",
        )
        .unwrap();
    assert_eq!(lines[0].text, TEXT);
}

#[test]
fn sending_the_same_recording_again_keeps_one_copy() {
    let mut room = Room::new();
    room.meet();
    let first = room.accept();
    room.meet();
    let second = room.accept();
    assert_eq!(first, second);
    assert_eq!(room.desktop.library().unwrap().recordings, [first]);
    assert_eq!(fs::read_dir(room.kept_audio()).unwrap().count(), 1);
}

#[test]
fn the_desktop_can_decline_before_and_after_the_recording_is_named() {
    let mut room = Room::new();
    room.meet();
    let visit = room.visit("digits", |step| {
        matches!(step, ReceiveStep::Comparing { .. })
    });
    let early = room.desktop.answer_handoff(&visit.session, true);
    assert!(early.unwrap_err().contains("번호를 확인한 뒤"));
    room.desktop.answer_handoff(&visit.session, false).unwrap();
    room.sent("a refusal", |step| *step == SendStep::Declined);
    room.visit("a refusal", |step| *step == ReceiveStep::Declined);

    room.meet();
    let named = room.compare();
    assert_ne!(named.session, visit.session);
    assert!(room.desktop.answer_handoff(&visit.session, true).is_err());
    room.desktop.answer_handoff(&named.session, false).unwrap();
    room.sent("a refusal", |step| *step == SendStep::Declined);
    room.visit("a refusal", |step| *step == ReceiveStep::Declined);
    room.assert_desktop_is_empty();
}

#[test]
fn a_phone_that_cancels_while_sending_leaves_nothing_on_the_desktop() {
    let mut room = Room::new();
    let started = room.meet();
    let visit = room.compare();
    let busy = room.desktop.store().unwrap();
    room.desktop.answer_handoff(&visit.session, true).unwrap();
    room.sent(
        "the last byte",
        |step| matches!(step, SendStep::Sending { sent, total } if sent == total),
    );
    room.phone.cancel_handoff(&started.session).unwrap();
    room.sent("the cancellation", |step| *step == SendStep::Cancelled);
    drop(busy);
    assert_eq!(room.desktop_failure(), Stop::Disconnected.reason());
    room.assert_desktop_is_empty();
}

#[test]
fn a_desktop_that_cancels_while_receiving_keeps_nothing_and_ends_the_phone_s_transfer() {
    let mut room = Room::new();
    room.meet();
    let visit = room.compare();
    let busy = room.desktop.store().unwrap();
    room.desktop.answer_handoff(&visit.session, true).unwrap();
    room.visit("the transfer", |step| {
        matches!(step, ReceiveStep::Receiving { .. })
    });
    room.desktop.answer_handoff(&visit.session, false).unwrap();
    drop(busy);
    room.visit("the cancellation", |step| *step == ReceiveStep::Cancelled);
    assert_eq!(room.phone_failure(), Stop::Disconnected.reason());
    room.assert_desktop_is_empty();
}

#[test]
fn cancelling_and_committing_at_the_same_moment_has_one_winner() {
    for _ in 0..500 {
        let control = Control::new(PATIENCE);
        let start = Barrier::new(2);
        let (cancelled, committed) = thread::scope(|scope| {
            let cancelling = scope.spawn(|| {
                start.wait();
                control.cancel()
            });
            start.wait();
            let committed = control.commit();
            (cancelling.join().unwrap(), committed)
        });
        assert_ne!(cancelled, committed);
        assert_eq!(control.is_open(), committed);
        assert_eq!((control.cancel(), control.commit()), (cancelled, committed));
    }
}

#[test]
fn a_phone_that_cancels_just_before_the_desktop_saves_leaves_nothing_there() {
    let room = Room::new();
    let (link, _) = room.act_as_checked_phone();
    room.assert_desktop_is_empty();
    drop(link);
    assert_eq!(room.desktop_failure(), Stop::Disconnected.reason());
    room.assert_desktop_is_empty();
}

#[test]
fn a_cancelled_phone_never_tells_the_desktop_to_keep_the_recording() {
    let mut room = Room::new();
    let (started, mut link, control) = room.act_as_filled_desktop();
    room.sent(
        "the last byte",
        |step| matches!(step, SendStep::Sending { sent, total } if sent == total),
    );
    room.phone.cancel_handoff(&started.session).unwrap();
    let _ = link.send(&Message::Ready, &control);
    let answer = link.receive(&control, PATIENCE);
    assert_eq!(answer, Err(Stop::Disconnected));
    room.sent("the cancellation", |step| *step == SendStep::Cancelled);
}

#[test]
fn a_phone_that_told_the_desktop_to_keep_the_recording_can_no_longer_cancel() {
    let mut room = Room::new();
    for receipt in [Some(true), Some(false), None] {
        let (started, mut link, control) = room.act_as_filled_desktop();
        link.send(&Message::Ready, &control).unwrap();
        assert_eq!(link.receive(&control, PATIENCE).unwrap(), Message::Keep);
        let saving = room.phone.handoff_status().unwrap().step;
        assert_eq!(saving, SendStep::Saving);
        let late = room.phone.cancel_handoff(&started.session);
        assert!(late.unwrap_err().contains("취소할 수 없습니다"));
        if let Some(saved) = receipt {
            link.send(&Message::Receipt { saved }, &control).unwrap();
        }
        drop(link);
        match receipt {
            Some(true) => {
                room.sent("a receipt", |step| *step == SendStep::Saved);
                assert!(room.phone.cancel_handoff(&started.session).is_err());
            }
            Some(false) => assert!(room.phone_failure().contains("저장하지 못했습니다")),
            None => assert_eq!(room.phone_failure(), Stop::Unconfirmed.reason()),
        }
    }
}

#[test]
fn a_desktop_that_was_told_to_keep_the_recording_saves_it_even_if_it_stops_receiving() {
    let room = Room::new();
    let (mut link, control) = room.act_as_checked_phone();
    let session = room.visitor().unwrap();
    let busy = room.desktop.store().unwrap();
    link.send(&Message::Keep, &control).unwrap();
    room.visit("the save", |step| *step == ReceiveStep::Saving);
    let late = room.desktop.answer_handoff(&session, false);
    assert!(late.unwrap_err().contains("취소할 수 없습니다"));
    thread::scope(|scope| {
        let stopping = scope.spawn(|| room.desktop.stop_receiving());
        wait_for("the end of the wait", || {
            room.desktop.receive_status().is_none().then_some(())
        });
        assert!(!stopping.is_finished());
        drop(busy);
        let receipt = link.receive(&control, PATIENCE).unwrap();
        assert_eq!(receipt, Message::Receipt { saved: true });
        drop(link);
        let last = stopping.join().unwrap().unwrap().visit.unwrap();
        assert_eq!(last.session, session);
        let ReceiveStep::Saved { recording } = last.step else {
            panic!("the last status names the saved recording: {last:?}");
        };
        assert_eq!(room.desktop.library().unwrap().recordings, [recording]);
    });
    assert_eq!(fs::read_dir(room.kept_audio()).unwrap().count(), 1);
}

#[test]
fn a_desktop_that_cancels_before_the_phone_s_last_word_keeps_nothing() {
    let room = Room::new();
    let (mut link, control) = room.act_as_checked_phone();
    let session = room.visitor().unwrap();
    room.desktop.answer_handoff(&session, false).unwrap();
    let _ = link.send(&Message::Keep, &control);
    assert_eq!(link.receive(&control, PATIENCE), Err(Stop::Disconnected));
    room.visit("the cancellation", |step| *step == ReceiveStep::Cancelled);
    room.assert_desktop_is_empty();
}

#[test]
fn only_the_first_answer_to_an_offer_counts() {
    let mut room = Room::new();
    room.meet();
    let declined = room.compare().session;
    room.desktop.answer_handoff(&declined, false).unwrap();
    let step = room.desktop.receive_status().unwrap().visit.unwrap().step;
    assert_eq!(step, ReceiveStep::Declined);
    for accept in [false, true] {
        let again = room.desktop.answer_handoff(&declined, accept);
        assert!(again.unwrap_err().contains("이미 거절한"));
    }
    room.sent("a refusal", |step| *step == SendStep::Declined);
    room.visit("a refusal", |step| *step == ReceiveStep::Declined);
    assert!(room.desktop.answer_handoff(&declined, true).is_err());
    assert!(room.desktop.answer_handoff(&declined, false).is_err());
    room.assert_desktop_is_empty();

    room.meet();
    let accepted = room.compare().session;
    let busy = room.desktop.store().unwrap();
    room.desktop.answer_handoff(&accepted, true).unwrap();
    let step = room.desktop.receive_status().unwrap().visit.unwrap().step;
    assert!(matches!(step, ReceiveStep::Receiving { .. }), "{step:?}");
    assert!(room.desktop.answer_handoff(&accepted, true).is_err());
    room.desktop.answer_handoff(&accepted, false).unwrap();
    assert!(room.desktop.answer_handoff(&accepted, false).is_err());
    drop(busy);
    room.visit("the cancellation", |step| *step == ReceiveStep::Cancelled);
    room.assert_desktop_is_empty();
}

#[test]
fn a_phone_from_another_network_gets_neither_an_answer_nor_a_visit() {
    let mut room = Room::new();
    for networks in [elsewhere, network::attached] {
        room.desktop.receiver = Receiver::new(Place {
            networks,
            ..Place::loopback(0)
        });
        let port = open_door(&room.desktop);
        room.phone.sender = Sender::new(Place::loopback(port));
        assert_eq!(room.phone.find_desktops().unwrap(), []);
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let call = link::call(address, "휴대폰".into(), &Control::new(PATIENCE));
        assert_eq!(call.err().unwrap(), Stop::Refused);
        assert!(room.visitor().is_none());
    }
}

#[test]
fn a_phone_calls_only_desktops_that_are_still_on_its_network() {
    static MOVED: AtomicBool = AtomicBool::new(false);
    fn networks() -> Vec<Network> {
        if MOVED.load(Ordering::SeqCst) {
            elsewhere()
        } else {
            vec![Network::new(Ipv4Addr::LOCALHOST, 8)]
        }
    }
    let mut room = Room::new();
    room.phone.sender = Sender::new(Place {
        networks,
        ..Place::loopback(open_door(&room.desktop))
    });
    let found = room.phone.find_desktops().unwrap();
    assert_eq!(found.len(), 1);

    MOVED.store(true, Ordering::SeqCst);
    let (id, revision) = (&room.recording.id, room.recording.revision);
    let call = room.phone.start_handoff(&found[0].id, id, revision);
    assert!(call.unwrap_err().contains("같은 네트워크에 있지 않은"));
    assert!(room.phone.handoff_status().is_none());
    assert_eq!(room.phone.find_desktops().unwrap(), []);
    assert!(room.visitor().is_none());
}

#[test]
fn a_search_asks_only_the_group_and_neighbours_on_its_own_networks() {
    let everywhere = Place {
        address: Ipv4Addr::UNSPECIFIED,
        ..Place::loopback(47_823)
    };
    let hotspot = Network::new(Ipv4Addr::new(172, 20, 10, 2), 30);
    let doors: Vec<_> = everywhere
        .doors(&[hotspot])
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        doors,
        [
            "239.255.71.83:47823",
            "172.20.10.1:47823",
            "172.20.10.2:47823",
            "172.20.10.3:47823"
        ]
    );
    let offline = everywhere.doors(&[]).unwrap_err();
    assert!(offline.contains("연결된 네트워크가 없습니다"));
}

#[test]
fn a_phone_that_vanishes_leaves_no_partial_recording() {
    let room = Room::new();
    let (offer, bytes) = room.bundle();
    for arrived in [0, bytes.len() / 2, bytes.len()] {
        let (mut link, control) = room.act_as_accepted_phone(&offer);
        link.write_all(&bytes[..arrived], &control).unwrap();
        link.flush(&control).unwrap();
        drop(link);
        assert_eq!(room.desktop_failure(), Stop::Disconnected.reason());
        room.assert_desktop_is_empty();
    }
}

#[test]
fn a_phone_that_falls_silent_mid_transfer_is_given_up_on() {
    let mut room = Room::new();
    room.desktop.receiver = Receiver::new(Place {
        patience: Duration::from_secs(3),
        ..Place::loopback(0)
    });
    let (offer, bytes) = room.bundle();
    let (mut link, control) = room.act_as_accepted_phone(&offer);
    link.write_all(&bytes[..bytes.len() / 2], &control).unwrap();
    link.flush(&control).unwrap();
    assert_eq!(room.desktop_failure(), Stop::Silent.reason());
    room.assert_desktop_is_empty();
}

#[test]
fn a_damaged_or_swapped_bundle_is_refused_and_the_phone_is_told() {
    let room = Room::new();
    let (offer, bytes) = room.bundle();
    let mut damaged = bytes.clone();
    *damaged.last_mut().unwrap() ^= 1;
    let mut unreadable = bytes.clone();
    unreadable[0] ^= 1;
    let renamed = Offer {
        title: "다른 녹음".into(),
        ..offer.clone()
    };
    for (offer, bytes, reason) in [
        (&offer, &damaged, "AudioMismatch"),
        (&offer, &unreadable, "지원하지 않는"),
        (&renamed, &bytes, "받기로 한 녹음과 다른"),
    ] {
        let (mut link, control) = room.act_as_accepted_phone(offer);
        link.write_all(bytes, &control).unwrap();
        link.flush(&control).unwrap();
        let receipt = link.receive(&control, PATIENCE).unwrap();
        assert_eq!(receipt, Message::Receipt { saved: false });
        drop(link);
        let failure = room.desktop_failure();
        assert!(failure.contains(reason), "{failure}");
        room.assert_desktop_is_empty();
    }
}

#[test]
fn impossible_transcript_count_never_reaches_desktop_confirmation() {
    let room = Room::new();
    let (offer, _) = room.bundle();
    for lines in [10_001, usize::MAX] {
        let invalid = Offer {
            lines,
            ..offer.clone()
        };
        let (link, _) = room.act_as_phone(&invalid);
        let visit = room.visit("offer admission", |step| {
            matches!(
                step,
                ReceiveStep::Offered { .. } | ReceiveStep::Failed { .. }
            )
        });
        assert_eq!(
            visit.step,
            ReceiveStep::Failed {
                reason: Stop::Confused.reason().into(),
            }
        );
        room.assert_desktop_is_empty();
        drop(link);
    }
}

#[test]
fn lengths_that_disagree_with_the_offer_never_become_a_recording() {
    let room = Room::new();
    let (offer, mut bytes) = room.bundle();
    let impossible = Offer {
        content_length: offer.content_length / 2,
        ..offer.clone()
    };
    let (link, _) = room.act_as_phone(&impossible);
    assert_eq!(room.desktop_failure(), Stop::Confused.reason());
    drop(link);

    bytes.push(0);
    let (mut link, control) = room.act_as_accepted_phone(&offer);
    link.write_all(&bytes, &control).unwrap();
    link.send(&Message::Receipt { saved: true }, &control)
        .unwrap();
    assert_eq!(room.desktop_failure(), Stop::Confused.reason());
    room.assert_desktop_is_empty();
}

#[test]
fn even_one_byte_more_than_announced_keeps_the_recording_out() {
    let room = Room::new();
    let (offer, bytes) = room.bundle();
    for extra in 1..=3 {
        let (mut link, control) = room.act_as_accepted_phone(&offer);
        let longer = [bytes.as_slice(), &vec![0; extra]].concat();
        link.write_all(&longer, &control).unwrap();
        link.flush(&control).unwrap();
        assert_eq!(room.desktop_failure(), Stop::Confused.reason());
        assert_eq!(link.receive(&control, PATIENCE), Err(Stop::Disconnected));
        room.assert_desktop_is_empty();

        let (mut link, control) = room.act_as_checked_phone();
        link.write_all(&vec![0; extra], &control).unwrap();
        let _ = link.send(&Message::Keep, &control);
        assert_eq!(room.desktop_failure(), Stop::Confused.reason());
        room.assert_desktop_is_empty();
    }
}

#[test]
fn a_desktop_serves_one_phone_at_a_time_until_it_stops_receiving() {
    let mut room = Room::new();
    room.meet();
    let visit = room.compare();
    let port = room.desktop.receiver.port().unwrap();
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let second = link::call(address, "다른 휴대폰".into(), &Control::new(PATIENCE));
    assert_eq!(second.err().unwrap(), Stop::Refused);
    let current = room.desktop.receive_status().unwrap().visit.unwrap();
    assert_eq!(current, visit);

    room.desktop.stop_receiving();
    assert!(room.desktop.receive_status().is_none());
    assert!(room.desktop.answer_handoff(&visit.session, true).is_err());
    assert_eq!(room.phone_failure(), Stop::Disconnected.reason());
    assert_eq!(room.phone.find_desktops().unwrap(), []);
    drop(TcpListener::bind(address).unwrap());
    room.assert_desktop_is_empty();
}

#[test]
fn the_phone_keeps_its_recording_when_the_desktop_vanishes_and_can_send_again() {
    let mut room = Room::new();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let beacon = Beacon::open(Place::loopback(port), port, "서재 맥".into()).unwrap();
    room.phone.sender = Sender::new(Place::loopback(port));
    let searching = AtomicBool::new(true);
    thread::scope(|scope| {
        scope.spawn(|| {
            while searching.load(Ordering::SeqCst) {
                beacon.answer_one();
            }
        });
        let started = room.start();
        searching.store(false, Ordering::SeqCst);
        let (socket, _) = listener.accept().unwrap();
        let control = Control::new(PATIENCE);
        let config = link::server_config().unwrap();
        let (mut link, _, _) = link::answer(socket, config, &control).unwrap();
        room.sent("digits", |step| matches!(step, SendStep::Comparing { .. }));
        room.phone.confirm_handoff(&started.session).unwrap();
        let offer = link.receive(&control, PATIENCE).unwrap();
        assert_eq!(offer, Message::Offer(room.bundle().0));
        link.send(&Message::Answer { accepted: true }, &control)
            .unwrap();
        link.read(&mut [0; 16], &control).unwrap();
    });
    assert_eq!(room.phone_failure(), Stop::Disconnected.reason());
    drop((listener, beacon));
    assert_eq!(
        room.phone.library().unwrap().recordings,
        [room.recording.clone()]
    );

    room.meet();
    assert_eq!(room.accept().name, room.recording.name);
}

#[test]
fn a_phone_sends_only_the_shown_revision_to_a_desktop_it_found() {
    let mut room = Room::new();
    let (id, revision) = (room.recording.id.clone(), room.recording.revision);
    let unknown = room.phone.start_handoff("192.0.2.1:47823", &id, revision);
    assert!(unknown.unwrap_err().contains("찾은 목록에 없는"));

    let started = room.meet();
    let found = room.phone.find_desktops().unwrap();
    let again = room.phone.start_handoff(&found[0].id, &id, revision);
    assert!(again.unwrap_err().contains("보내는 중"));
    assert!(room.phone.confirm_handoff("another").is_err());
    assert!(room.phone.cancel_handoff("another").is_err());
    room.phone.cancel_handoff(&started.session).unwrap();
    room.sent("the cancellation", |step| *step == SendStep::Cancelled);
    let late = room.phone.confirm_handoff(&started.session);
    assert!(
        late.unwrap_err()
            .contains("번호를 확인하는 단계가 아닙니다")
    );

    let stale = room.phone.start_handoff(&found[0].id, &id, revision + 1);
    assert_eq!(
        stale.unwrap_err(),
        seamone_core::review::Error::StaleRevision.to_string()
    );
    room.assert_desktop_is_empty();
}

#[test]
fn closing_the_library_ends_both_sides() {
    let mut room = Room::new();
    room.meet();
    room.compare();
    room.phone.close();
    room.sent("the end", |step| *step == SendStep::Cancelled);
    assert_eq!(room.desktop_failure(), Stop::Disconnected.reason());
    room.desktop.close();
    assert!(room.desktop.receive_status().is_none());
}
