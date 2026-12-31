//! Public fixtures only. No network calls from the library transaction.
use super::{Store, handoff::Ticket};
use crate::{
    playback_evidence::mutate_after_playback,
    store_tests::{Fixture, system_entropy},
    training::output::{Trained, installed_model, installed_version},
};
use seamone_asr::{OutputAdapter, SMALL_SHA256};
use seamone_client::{
    Offer,
    contribution::NoisyUpdate,
    evaluation::{Evaluator, Measurement, Metric, Unavailable},
    outbox::{Outbox, Seat},
};
use seamone_core::review::{Action, EligibleExample, Request, Segment, Verdict};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// A device's open library, its reviewed example and the outbox of one round.
#[derive(Clone, Copy)]
pub(crate) struct Device<'a> {
    pub(crate) store: &'a Store,
    pub(crate) example: &'a EligibleExample,
    pub(crate) outbox: &'a Path,
}

/// One confirmed next token and the frozen decoder's scores for it.
struct Answer {
    source: [u8; 32],
    scores: Vec<f32>,
    token: usize,
}

/// The device's own evaluation. It applies an adapter to the decoder scores of
/// withheld answers and counts the tokens that the decoder would then get wrong.
pub(crate) struct Withheld {
    installed: Vec<f32>,
    answers: Vec<Answer>,
}

impl Withheld {
    /// The token whose score `synthetic_adapter` raises, and its closest rival.
    const RAISED: usize = 0;
    const RIVAL: usize = 21;
    /// A bounded change moves one score by just under one half, so it can turn any
    /// answer with this lead.
    const WITHIN_REACH: f32 = 0.25;

    /// One wrong and one right answer. A change that raises `RAISED` repairs the
    /// first. A change that lowers it or raises `RIVAL` breaks the second.
    pub(crate) fn repairable() -> Self {
        Self::of(&[
            (Self::RAISED, Self::RIVAL, Self::WITHIN_REACH),
            (Self::RAISED, Self::RAISED, Self::WITHIN_REACH),
        ])
    }

    /// Each answer is a confirmed token, the token that the base decoder prefers and
    /// its lead over every other token.
    fn of(answers: &[(usize, usize, f32)]) -> Self {
        let answers = answers.iter().map(|&(token, leader, lead)| {
            let mut scores = vec![0.0_f32; OutputAdapter::COEFFICIENT_COUNT / 4];
            for index in 0..128 {
                scores[index * 96] = 1.0;
            }
            scores[Self::RIVAL] = 1.0;
            scores[leader] = 1.0 + lead;
            let mut source = Sha256::new();
            for score in &scores {
                source.update(score.to_le_bytes());
            }
            Answer {
                source: source.finalize().into(),
                scores,
                token,
            }
        });
        Self {
            installed: vec![0.0; OutputAdapter::COEFFICIENT_COUNT],
            answers: answers.collect(),
        }
    }

    fn sources(&self) -> Vec<[u8; 32]> {
        self.answers.iter().map(|answer| answer.source).collect()
    }

    fn errors(&self, adapter: &[f32]) -> Result<usize, String> {
        let adapter = OutputAdapter::decode(&encoded(adapter))?;
        self.answers.iter().try_fold(0, |errors, answer| {
            let scores = adapter.corrected(&answer.scores)?;
            let chosen = (0..scores.len()).max_by(|&a, &b| scores[a].total_cmp(&scores[b]));
            Ok(errors + usize::from(chosen != Some(answer.token)))
        })
    }
}

impl Evaluator for Withheld {
    fn set_version(&self) -> [u8; 32] {
        let mut set = Sha256::new();
        for answer in &self.answers {
            set.update(answer.source);
            set.update((answer.token as u64).to_le_bytes());
        }
        set.finalize().into()
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        let errors = self.errors(adapter).map_err(|_| Unavailable)?;
        Ok(vec![Measurement {
            language: "ko".into(),
            metric: Metric::Word,
            errors: errors as u64,
            total: self.answers.len() as u64,
        }])
    }
}

pub(crate) struct Trial {
    ticket: Ticket,
    sample: NoisyUpdate,
    judgement: String,
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn public_header(offer: Offer) -> Vec<u8> {
    let model = offer.key.model;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&offer.key.round.to_le_bytes());
    bytes.extend_from_slice(&model.base);
    bytes.extend_from_slice(&model.adapter_layout);
    bytes.extend_from_slice(&model.adapter_version.to_le_bytes());
    bytes.extend_from_slice(&offer.coefficients.get().to_le_bytes());
    bytes.extend_from_slice(&offer.participants.get().to_le_bytes());
    bytes.extend_from_slice(&offer.expires_at_unix_seconds.to_le_bytes());
    bytes
}

/// The local test driver needs the three public samples to compute its reference
/// sum. It starts the Flower server separately with only the protocol pipes. Each
/// scenario is a new round with its own roster, so each device evaluates and stores
/// its change again in an outbox of its own.
pub(crate) fn check_public_mean(devices: [Device; 3], offer: Offer, revoke: impl FnOnce()) {
    assert_eq!(offer.key.round, 7);
    assert_eq!(offer.participants.get(), 3);
    let evidence = |slot: u8| {
        let Device { store, example, .. } = devices[usize::from(slot)];
        current_evidence(store, example.segment())
    };
    let round = |scenario: &str, check: &mut dyn FnMut(u8, u8) -> Option<[u8; 32]>| {
        let contribute = |seat: Seat| {
            let device = devices[seat.slot as usize];
            let outbox = device.outbox.with_extension(scenario);
            let outbox = outbox.as_path();
            stored_input(Device { outbox, ..device }, offer, seat)
        };
        run_driver(offer, scenario, contribute, check);
    };
    let Device { store, example, .. } = devices[1];
    round("success", &mut |slot, _| evidence(slot));

    let weights = store.candidate(example).unwrap().unwrap();
    let candidate = store.candidates.join(super::handoff::id(&weights));
    round("candidate", &mut |slot, point| {
        if (slot, point) == (1, b'P') {
            assert!(evidence(slot).is_some());
            std::fs::write(&candidate, b"changed test adapter").unwrap();
        }
        evidence(slot)
    });
    assert!(evidence(0).is_some() && evidence(2).is_some());
    std::fs::write(candidate, weights).unwrap();
    assert!(evidence(1).is_some());
    let source = store
        .audio
        .existing_path(&example.segment().recording_id)
        .unwrap();
    let original = std::fs::read(&source).unwrap();
    round("source", &mut |slot, point| {
        if (slot, point) == (1, b'S') {
            assert!(evidence(slot).is_some());
            std::fs::write(&source, b"changed test recording").unwrap();
        }
        evidence(slot)
    });
    assert!(evidence(0).is_some() && evidence(2).is_some());
    std::fs::write(source, original).unwrap();
    assert!(evidence(1).is_some());
    round("expiry", &mut |slot, _| evidence(slot));
    let mut cancel = Some(revoke);
    round("revoke", &mut |slot, point| {
        if (slot, point) == (1, b'R') {
            assert!(evidence(slot).is_some());
            cancel.take().unwrap()();
        }
        evidence(slot)
    });
    assert!(cancel.is_none());
    assert!(evidence(0).is_some() && evidence(2).is_some());
}

/// What the library allows now, from a new selection of the completed work.
fn current_evidence(store: &Store, segment: &Segment) -> Option<[u8; 32]> {
    let ticket = Ticket::select(&store.db, &segment.id, segment.revision).ok()??;
    ticket
        .with_current(store, None, |stored| {
            Trained::decode(stored)?.current(store).map(drop)
        })
        .ok()?;
    Some(ticket.evidence())
}

/// Evaluate and store this device's change, then tell the driver where it is. The
/// driver uses the integers only to compute its reference sum.
fn stored_input(device: Device, offer: Offer, seat: Seat) -> Vec<u8> {
    let mut trial =
        Trial::sample_verified(device, offer, seat, &mut Withheld::repairable(), now()).unwrap();
    let place = device.outbox.to_str().unwrap();
    let mut bytes = u32::try_from(place.len()).unwrap().to_le_bytes().to_vec();
    bytes.extend_from_slice(place.as_bytes());
    trial
        .with_local_input(device.store, offer, seat.slot, now, |values| {
            bytes.extend(values.iter().flat_map(|value| value.to_le_bytes()));
            Ok(())
        })
        .unwrap();
    bytes
}

/// The driver names its roster first. Each device then stores its change for it.
fn run_driver(
    offer: Offer,
    scenario: &str,
    contribute: impl Fn(Seat) -> Vec<u8>,
    check: impl FnMut(u8, u8) -> Option<[u8; 32]>,
) {
    use std::process::{Command, Stdio};
    let mut driver = Command::new("uv")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args([
            "run",
            "--isolated",
            "--no-project",
            "--python",
            "3.12",
            "--with-requirements",
            "scripts/secagg-requirements.txt",
            "python",
            "-m",
            "scripts.test_secagg",
            "--library",
            scenario,
        ])
        .env("FLWR_TELEMETRY_ENABLED", "0")
        .env_remove("SEAMONE_WHISPER_MODEL")
        .env_remove("SEAMONE_TRAINING_FIXTURE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut decisions = driver.stdin.take().unwrap();
    let mut requests = driver.stdout.take().unwrap();
    let mut session = [0; 32];
    let result = decisions
        .write_all(&public_header(offer))
        .and_then(|()| requests.read_exact(&mut session))
        .and_then(|()| {
            (0..offer.participants.get())
                .try_for_each(|slot| decisions.write_all(&contribute(Seat { slot, session })))
        })
        .and_then(|()| answer_checks(requests, decisions, scenario, check));
    let status = driver.wait().unwrap();
    result.unwrap();
    assert!(status.success());
}

/// What the driver must have asked the second device's library by the end.
struct Expected {
    denied: Option<u8>,
    questions: &'static [u8],
    unasked: &'static [u8],
    completed: bool,
}

fn expected(scenario: &str) -> Option<Expected> {
    let (denied, questions, unasked, completed): (_, &[u8], &[u8], _) = match scenario {
        "success" | "restart" => (None, b"PSRU", b"", true),
        "expiry" => (None, b"PSRU", b"", false),
        "candidate" => (Some(b'P'), b"PSU", b"", false),
        "source" => (Some(b'S'), b"PSU", b"", false),
        "revoke" | "restart-revoke" | "restart-source" => (Some(b'R'), b"PSRU", b"", false),
        "restart-reconfirm" | "restart-expiry" => (None, b"PSRU", b"U", false),
        _ => return None,
    };
    Some(Expected {
        denied,
        questions,
        unasked,
        completed,
    })
}

fn answer_checks(
    mut requests: impl Read,
    mut decisions: impl Write,
    scenario: &str,
    mut check: impl FnMut(u8, u8) -> Option<[u8; 32]>,
) -> io::Result<()> {
    let expected = expected(scenario).ok_or(io::ErrorKind::InvalidInput)?;
    let mut remaining: [&[u8]; 3] = [b"PSU", expected.questions, b"PSU"];
    let mut denied = None;
    let mut slot = [0];
    while requests.read(&mut slot)? == 1 {
        let mut point = [0];
        requests.read_exact(&mut point)?;
        let slot = slot[0];
        let steps = remaining
            .get_mut(usize::from(slot))
            .ok_or(io::ErrorKind::InvalidData)?;
        *steps = steps
            .strip_prefix(&point)
            .ok_or(io::ErrorKind::InvalidData)?;
        let evidence = check(slot, point[0]);
        if evidence.is_none() {
            *steps = &[];
            if slot != 1 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            denied = Some(point[0]);
        }
        let answer = if evidence.is_some() { b'Y' } else { b'N' };
        decisions.write_all(&[slot, point[0], answer])?;
        decisions.write_all(&evidence.unwrap_or_default())?;
    }
    if denied != expected.denied
        || remaining[1] != expected.unasked
        || (expected.completed && remaining.iter().any(|steps| !steps.is_empty()))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

impl Trial {
    pub(crate) fn sample_verified(
        device: Device,
        offer: Offer,
        seat: Seat,
        withheld: &mut Withheld,
        now: u64,
    ) -> Result<Self, String> {
        let Device { store, example, .. } = device;
        let segment = example.segment();
        if store.eligible(&segment.id, segment.revision)? != *example {
            return Err("검수 상태가 바뀌었습니다.".into());
        }
        let ticket = Ticket::select(&store.db, &segment.id, segment.revision)?
            .ok_or("현재 검수에 맞는 학습 결과가 없습니다.")?;
        let mut original = Vec::new();
        ticket.with_current(store, None, |bytes| {
            original.extend_from_slice(bytes);
            Ok(())
        })?;
        let trained = Trained::decode(&original)?;
        let update = trained.current(store)?;
        let model = installed_model(store)?;
        let recording = store.audio.existing_path(&segment.recording_id)?;
        let trained_on = Sha256::digest(std::fs::read(recording).map_err(|e| e.to_string())?);
        let installed = withheld.installed.clone();
        let sources = withheld.sources();
        let evaluated = update
            .evaluate(&installed, &[trained_on.into()], &sources, withheld)
            .map_err(|e| format!("{e:?}"))?;
        let judgement = evaluated.judgement().to_string();
        let sample = Outbox::begin(device.outbox, model, offer, seat, ticket.evidence(), now)
            .and_then(|outbox| outbox.sample_once(evaluated, now, system_entropy))
            .map_err(|e| format!("{e:?}"))?;
        Ok(Self {
            ticket,
            sample,
            judgement,
        })
    }

    pub(crate) fn with_local_input(
        &mut self,
        store: &Store,
        offer: Offer,
        slot: u32,
        clock: impl FnOnce() -> u64,
        consume: impl FnOnce(&[i32]) -> Result<(), String>,
    ) -> Result<(), String> {
        self.ticket.with_current(store, None, |stored| {
            Trained::decode(stored)?.current(store)?;
            let input = self
                .sample
                .local_input(offer, slot, clock())
                .map_err(|e| format!("{e:?}"))?;
            consume(input)
        })
    }
}

/// One device's library on disk. Each question opens it again, as a new process does.
struct Library {
    fixture: Fixture,
    segment: Segment,
}

impl Library {
    fn trained(adapter: &[u8]) -> Self {
        let fixture = Fixture::new();
        let (store, segment) = fixture.transcribed();
        drop(store);
        let mut library = Self { fixture, segment };
        library.confirm_and_train(adapter);
        library
    }

    fn review(&mut self, action: Action) {
        let request = Request {
            event_id: uuid::Uuid::new_v4().to_string(),
            segment_id: self.segment.id.clone(),
            expected_revision: self.segment.revision,
            action,
        };
        self.segment = mutate_after_playback(&mut self.fixture.store(), &request).unwrap();
    }

    fn confirm_and_train(&mut self, adapter: &[u8]) {
        let verdict = Verdict::Yes;
        self.review(Action::Judge { verdict });
        let mut store = self.fixture.store();
        let example = store.next_job().unwrap().unwrap();
        let trained = trained_here(&store, adapter);
        store.publish_candidate(&example, &trained).unwrap();
    }

    fn install(&self, version: &str) {
        let store = self.fixture.store();
        store.set_setting("adapter_version", version).unwrap();
    }

    fn with_device<T>(&self, use_device: impl FnOnce(Device) -> T) -> T {
        let store = &self.fixture.store();
        let segment = &self.segment;
        let example = &store.eligible(&segment.id, segment.revision).unwrap();
        let outbox = &self.fixture.root.join("outbox");
        use_device(Device {
            store,
            example,
            outbox,
        })
    }

    fn evidence(&self) -> Option<[u8; 32]> {
        current_evidence(&self.fixture.store(), &self.segment)
    }

    fn source(&self) -> PathBuf {
        let recording = &self.segment.recording_id;
        self.fixture.store().audio.existing_path(recording).unwrap()
    }

    fn replace_source(&self) {
        std::fs::write(self.source(), b"changed test recording").unwrap();
    }
}

fn encoded(coefficients: &[f32]) -> Vec<u8> {
    let mut bytes = OutputAdapter::LAYOUT_TAG.to_vec();
    bytes.extend_from_slice(SMALL_SHA256.as_bytes());
    bytes.extend(coefficients.iter().flat_map(|value| value.to_le_bytes()));
    bytes
}

/// The change of one token's score. The bound cuts it to just under one half.
fn change_of(token: usize, coefficient: f32) -> Vec<u8> {
    let mut coefficients = vec![0.0; OutputAdapter::COEFFICIENT_COUNT];
    coefficients[token * 4] = coefficient;
    encoded(&coefficients)
}

/// A change that raises the score of the first token.
pub(crate) fn synthetic_adapter() -> Vec<u8> {
    change_of(Withheld::RAISED, 0.5)
}

/// Changes that lower the first token or raise its rival by the same bounded amount.
pub(crate) fn harmful_adapters() -> [Vec<u8>; 2] {
    [
        change_of(Withheld::RAISED, -0.5),
        change_of(Withheld::RIVAL, 0.5),
    ]
}

/// What this library stores when training from its installed version gives `adapter`.
pub(crate) fn trained_here(store: &Store, adapter: &[u8]) -> Vec<u8> {
    let adapter = OutputAdapter::decode(adapter).unwrap();
    let version = installed_version(store).unwrap();
    Trained::new(adapter, version).unwrap().encode()
}

/// A round for the version that this library has installed.
fn offered(library: &Library, round: u64) -> Offer {
    let model = installed_model(&library.fixture.store()).unwrap();
    Offer {
        key: seamone_client::RoundKey { model, round },
        coefficients: 207_460_u32.try_into().unwrap(),
        participants: 3_u32.try_into().unwrap(),
        expires_at_unix_seconds: now() + 600,
    }
}

const SEAT: Seat = Seat {
    slot: 1,
    session: [3; 32],
};

/// Runs this device's own evaluation and returns its record.
fn evaluated(library: &Library, offer: Offer, withheld: &mut Withheld) -> Result<String, String> {
    library.with_device(|device| {
        Trial::sample_verified(device, offer, SEAT, withheld, now()).map(|trial| trial.judgement)
    })
}

#[test]
fn only_a_change_that_keeps_every_withheld_answer_is_stored() {
    let library = Library::trained(&synthetic_adapter());
    let offer = offered(&library, 7);
    let outbox = library.fixture.root.join("outbox");
    let (raised, rival) = (Withheld::RAISED, Withheld::RIVAL);
    let mut worse = Withheld::of(&[(rival, rival, Withheld::WITHIN_REACH)]);
    let refused = evaluated(&library, offer, &mut worse).unwrap_err();
    assert!(refused.contains("Regressed"), "{refused}");
    let mut mixed = Withheld::of(&[
        (raised, rival, Withheld::WITHIN_REACH),
        (rival, rival, Withheld::WITHIN_REACH),
        (rival, rival, 0.3),
    ]);
    let refused = evaluated(&library, offer, &mut mixed).unwrap_err();
    assert!(refused.contains("Regressed"), "{refused}");
    assert!(!outbox.exists());

    let record = evaluated(&library, offer, &mut Withheld::repairable()).unwrap();
    assert!(record.contains("outcome passed"), "{record}");
    assert!(record.contains("ko word 1 -> 0 of 2"), "{record}");
    assert!(outbox.join("7.sample").exists());
}

#[test]
fn the_recording_that_trained_a_change_cannot_judge_it() {
    let library = Library::trained(&synthetic_adapter());
    let offer = offered(&library, 7);
    let mut withheld = Withheld::repairable();
    withheld.answers[1].source = Sha256::digest(std::fs::read(library.source()).unwrap()).into();
    let refused = evaluated(&library, offer, &mut withheld).unwrap_err();
    assert_eq!(refused, "Withheld");
    assert!(!library.fixture.root.join("outbox").exists());
}

#[test]
fn a_harmful_change_fails_the_same_evaluation_that_a_repair_passes() {
    for harmful in harmful_adapters() {
        let library = Library::trained(&harmful);
        let offer = offered(&library, 7);
        let refused = evaluated(&library, offer, &mut Withheld::repairable()).unwrap_err();
        assert!(refused.contains("Regressed"), "{refused}");
        assert!(!library.fixture.root.join("outbox").exists());
    }
}

#[test]
fn a_change_trained_before_a_release_joins_no_round_after_it() {
    let library = Library::trained(&synthetic_adapter());
    let before = offered(&library, 7);
    assert!(library.evidence().is_some());
    library.install("7");
    let next = offered(&library, 8);
    assert_eq!(next.key.model.adapter_version, 7);
    for offer in [before, next] {
        let refused = evaluated(&library, offer, &mut Withheld::repairable()).unwrap_err();
        assert_eq!(refused, "학습한 뒤 설치된 어댑터의 버전이 바뀌었습니다.");
    }
    assert!(!library.fixture.root.join("outbox").exists());
    assert_eq!(library.evidence(), None);

    library.install("0");
    assert!(library.evidence().is_some());
    evaluated(&library, before, &mut Withheld::repairable()).unwrap();
}

#[test]
fn a_release_after_the_evaluation_stops_the_submission() {
    let library = Library::trained(&synthetic_adapter());
    let offer = offered(&library, 7);
    library.with_device(|device| {
        let mut withheld = Withheld::repairable();
        let mut trial = Trial::sample_verified(device, offer, SEAT, &mut withheld, now()).unwrap();
        library.install("7");
        let submitted =
            trial.with_local_input(device.store, offer, SEAT.slot, now, |_| unreachable!());
        assert!(submitted.is_err());
        library.install("0");
        trial
            .with_local_input(device.store, offer, SEAT.slot, now, |_| Ok(()))
            .unwrap();
    });
}

#[test]
fn after_a_release_a_device_joins_only_the_round_of_its_installed_version() {
    let mut library = Library::trained(&synthetic_adapter());
    let before = offered(&library, 7);
    library.install("7");
    let next = offered(&library, 8);
    assert_eq!(before.key.model.adapter_version, 0);
    assert_eq!(next.key.model.adapter_version, 7);
    library.review(Action::Invalidate);
    library.confirm_and_train(&synthetic_adapter());

    let lead = 0.75;
    let mut withheld = Withheld::of(&[(Withheld::RAISED, Withheld::RIVAL, lead)]);
    withheld.installed[0] = 0.0625;
    let refused = evaluated(&library, before, &mut withheld).unwrap_err();
    assert_eq!(refused, "Scope");
    let record = evaluated(&library, next, &mut withheld).unwrap();
    assert!(record.contains("adapter_version 7"), "{record}");
    assert!(record.contains("ko word 1 -> 0 of 1"), "{record}");
}

#[test]
fn a_killed_device_resumes_only_while_its_library_still_allows_it() {
    let bytes = synthetic_adapter();
    for scenario in [
        "restart",
        "restart-revoke",
        "restart-reconfirm",
        "restart-source",
        "restart-expiry",
    ] {
        let libraries = [(); 3].map(|()| std::cell::RefCell::new(Library::trained(&bytes)));
        let offer = offered(&libraries[0].borrow(), 7);
        let contribute = |seat: Seat| {
            let library = libraries[seat.slot as usize].borrow();
            library.with_device(|device| stored_input(device, offer, seat))
        };
        run_driver(offer, scenario, contribute, |slot, point| {
            let mut library = libraries[usize::from(slot)].borrow_mut();
            if (slot, point) == (1, b'R') {
                assert!(library.evidence().is_some());
                match scenario {
                    "restart-revoke" => library.review(Action::Invalidate),
                    "restart-reconfirm" => {
                        library.review(Action::Invalidate);
                        library.confirm_and_train(&bytes);
                    }
                    "restart-source" => library.replace_source(),
                    _ => (),
                }
            }
            library.evidence()
        });
    }
}

#[test]
fn device_checks_bind_each_answer_to_its_slot_and_stage() {
    let mut answers = Vec::new();
    let requests = b"\x02P\x01P\x00P\x01S\x00S\x02S\x01R\x02U\x00U\x01U";
    let evidence = [5; 32];
    answer_checks(&requests[..], &mut answers, "success", |_, _| {
        Some(evidence)
    })
    .unwrap();
    assert_eq!(
        answers,
        requests
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|q| [&[q[0], q[1], b'Y'][..], &evidence].concat())
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_denial_for_another_participant_is_not_a_successful_round() {
    let queries = b"\x00P\x01P\x01S\x01R\x01U\x02P\x02S\x02U";
    let deny_first = |slot, _| (slot != 0).then_some([5; 32]);
    assert!(answer_checks(&queries[..], io::sink(), "success", deny_first).is_err());
}

#[test]
fn a_denied_device_cannot_ask_again_or_skip_a_check() {
    let mut answers = Vec::new();
    let request = b"\x01P\x01S\x01R\x01U";
    let error = answer_checks(&request[..], &mut answers, "revoke", |_, point| {
        (point != b'R').then_some([5; 32])
    });
    assert_eq!(error.unwrap_err().kind(), io::ErrorKind::InvalidData);
    let answer = |text: &[u8], evidence| [text, &[evidence; 32]].concat();
    assert_eq!(
        answers,
        [
            answer(b"\x01PY", 5),
            answer(b"\x01SY", 5),
            answer(b"\x01RN", 0)
        ]
        .concat()
    );
    for invalid in [
        b"\x03P".as_slice(),
        b"\x01",
        b"\x01S",
        b"\x01P\x01P",
        b"\x01P\x01S\x01U",
        b"",
    ] {
        let allow = |_, _| Some([5; 32]);
        assert!(answer_checks(invalid, io::sink(), "success", allow).is_err());
    }
}
