//! The desktop's side: answer searches, let the person accept one recording, then keep it.

use super::{Control, PERSON, Place, Stop, beacon::Beacon, device_name, link};
use crate::{
    handoff::{self, ReceivedBundle},
    store::Store,
    training::Foreground,
};
use rustls::{ServerConfig, ServerConnection};
use seamone_core::{
    nearby::{Message, Offer, ReceiveStatus, ReceiveStep, Visit},
    review::RecordingInfo,
};
use std::{
    io::{self, Read},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Instant,
};

/// Where an accepted recording goes.
#[derive(Clone)]
pub(crate) struct Shelf {
    pub(crate) store: Arc<Mutex<Store>>,
    pub(crate) foreground: Arc<Foreground>,
}

impl Shelf {
    /// Checks the whole bundle against the offer without showing it in the library.
    fn unpack(
        &self,
        offer: &Offer,
        bundle: impl Read,
        control: &Control,
    ) -> Result<ReceivedBundle, String> {
        let library = self.store()?.audio.clone();
        let bundle = handoff::decode(&library, bundle, None, || control.is_open())?;
        if !offer.describes(bundle.manifest()) {
            return Err("받기로 한 녹음과 다른 내용이 도착해 저장하지 않았습니다.".into());
        }
        Ok(bundle)
    }

    /// Neither side can cancel any more, so only a failure keeps the recording out of the library.
    fn keep(&self, bundle: ReceivedBundle) -> Result<RecordingInfo, String> {
        self.store()?.save_handoff(bundle, || true)
    }

    fn store(&self) -> Result<MutexGuard<'_, Store>, String> {
        self.store
            .lock()
            .map_err(|_| "보관함을 다시 여세요.".into())
    }
}

pub(crate) struct Receiver {
    place: Place,
    open: Mutex<Option<Wait>>,
}

struct Wait {
    desk: Arc<Desk>,
    thread: JoinHandle<()>,
}

/// One wait for phones, from the button that starts it to the one that ends it.
struct Desk {
    name: String,
    place: Place,
    #[cfg(any(test, feature = "test-support"))]
    port: u16,
    open: AtomicBool,
    visitor: Mutex<Option<Visitor>>,
}

struct Visitor {
    control: Arc<Control>,
    visit: Visit,
    /// The announced bytes of the offered bundle.
    total: u64,
}

impl Visitor {
    /// What the person decided stays on the screen while the connection is still being closed.
    fn show(&mut self, step: ReceiveStep) {
        if !self.visit.step.is_over() {
            self.visit.step = step;
        }
    }
}

impl Desk {
    fn visitor(&self) -> MutexGuard<'_, Option<Visitor>> {
        self.visitor.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn status(&self) -> ReceiveStatus {
        ReceiveStatus {
            name: self.name.clone(),
            visit: self.visitor().as_ref().map(|visitor| visitor.visit.clone()),
        }
    }

    fn welcome(&self, control: &Arc<Control>, sender: String, code: String) {
        *self.visitor() = Some(Visitor {
            control: Arc::clone(control),
            visit: Visit {
                session: control.session.clone(),
                sender,
                step: ReceiveStep::Comparing { code },
            },
            total: 0,
        });
    }

    fn present(&self, code: String, offer: &Offer, total: u64) {
        if let Some(visitor) = self.visitor().as_mut() {
            visitor.total = total;
            visitor.show(ReceiveStep::Offered {
                code,
                title: offer.title.clone(),
                samples: offer.audio.samples,
                lines: offer.lines,
            });
        }
    }

    fn show(&self, step: ReceiveStep) {
        if let Some(visitor) = self.visitor().as_mut() {
            visitor.show(step);
        }
    }

    /// Only the first answer counts, and the status says so before the lock is released: an
    /// accepted offer is a transfer that can be cancelled once, and a refusal is the end.
    fn answer(&self, session: &str, accepted: bool) -> Result<(), String> {
        const TOO_LATE: &str = "이미 받기로 했거나 끝난 전송입니다.";
        let mut visitor = self.visitor();
        let Visitor {
            control,
            visit,
            total,
        } = visitor
            .as_mut()
            .filter(|visitor| visitor.visit.session == session)
            .ok_or("이미 다른 전송으로 바뀌었습니다.")?;
        visit.step = match (&visit.step, accepted) {
            (ReceiveStep::Offered { .. }, true) if control.decide(true) => ReceiveStep::Receiving {
                received: 0,
                total: *total,
            },
            (ReceiveStep::Comparing { .. }, true) => {
                return Err("휴대폰에서 번호를 확인한 뒤에 받을 수 있습니다.".into());
            }
            (ReceiveStep::Offered { .. } | ReceiveStep::Comparing { .. }, false)
                if control.decide(false) =>
            {
                ReceiveStep::Declined
            }
            (ReceiveStep::Receiving { .. }, false) if control.cancel() => ReceiveStep::Cancelled,
            (ReceiveStep::Declined, _) => return Err("이미 거절한 전송입니다.".into()),
            (ReceiveStep::Saving, false) => {
                return Err("이미 저장하기 시작해 취소할 수 없습니다.".into());
            }
            _ => return Err(TOO_LATE.into()),
        };
        Ok(())
    }

    /// Gives up the right to cancel, unless the person has used it.
    fn commit(&self, control: &Control) -> Result<(), Stop> {
        let mut visitor = self.visitor();
        if !control.commit() {
            return Err(Stop::Cancelled);
        }
        if let Some(visitor) = visitor.as_mut() {
            visitor.visit.step = ReceiveStep::Saving;
        }
        Ok(())
    }

    /// Answers searches and callers in turns. A caller from another network is hung up on before it
    /// can say anything. So is one that comes during another visit, which its phone reports as a
    /// busy desktop.
    fn attend(
        self: &Arc<Self>,
        listener: &TcpListener,
        beacon: &Beacon,
        config: &Arc<ServerConfig>,
        library: &Shelf,
    ) {
        let mut current: Option<(Arc<Control>, JoinHandle<()>)> = None;
        while self.open.load(Ordering::SeqCst) {
            beacon.answer_one();
            let Ok((socket, caller)) = listener.accept() else {
                continue;
            };
            let is_busy = current
                .as_ref()
                .is_some_and(|(_, visit)| !visit.is_finished());
            if is_busy || !self.place.reaches(caller.ip()) {
                continue;
            }
            let control = Arc::new(Control::new(self.place.patience));
            let desk = Arc::clone(self);
            let (config, library, visiting) =
                (Arc::clone(config), library.clone(), control.clone());
            current = thread::Builder::new()
                .name("handoff-receive".into())
                .spawn(move || desk.receive(socket, config, &library, &visiting))
                .ok()
                .map(|visit| (control, visit));
        }
        if let Some((control, visit)) = current {
            control.cancel();
            let _ = visit.join();
        }
    }

    /// A caller that never gets as far as the digits leaves no trace on the screen.
    fn receive(
        &self,
        socket: TcpStream,
        config: Arc<ServerConfig>,
        library: &Shelf,
        control: &Arc<Control>,
    ) {
        let answered = socket
            .set_nonblocking(false)
            .map_err(|_| Stop::Disconnected)
            .and_then(|()| link::answer(socket, config, control));
        let Ok((link, sender, code)) = answered else {
            return;
        };
        self.welcome(control, sender, code.clone());
        let end = self
            .host(link, code, library, control)
            .unwrap_or_else(|stop| match stop {
                Stop::Cancelled => ReceiveStep::Cancelled,
                other => ReceiveStep::Failed {
                    reason: other.reason().into(),
                },
            });
        self.show(end);
    }

    fn host(
        &self,
        mut link: link::Link<ServerConnection>,
        code: String,
        library: &Shelf,
        control: &Control,
    ) -> Result<ReceiveStep, Stop> {
        let deadline = Instant::now() + PERSON;
        let offer = loop {
            match link.poll(control)? {
                Some(Message::Offer(offer)) => break offer,
                Some(_) => return Err(Stop::Confused),
                None if control.answer() == Some(false) => return decline(link, control),
                None if Instant::now() < deadline => {}
                None => return Err(Stop::Silent),
            }
        };
        let total = offer.layout().map_err(|_| Stop::Confused)?.content_length();
        self.present(code, &offer, total);

        let deadline = Instant::now() + PERSON;
        let accepted = loop {
            if let Some(accepted) = control.answer() {
                break accepted;
            }
            link.stay(control)?;
            if Instant::now() >= deadline {
                return Err(Stop::Silent);
            }
        };
        if !accepted {
            return decline(link, control);
        }

        let _foreground = library.foreground.enter();
        link.send(&Message::Answer { accepted }, control)?;
        let mut bundle = Incoming {
            link: &mut link,
            control,
            received: 0,
            total,
            stop: None,
            show: |received| self.show(ReceiveStep::Receiving { received, total }),
        };
        let unpacked = library.unpack(&offer, &mut bundle, control);
        bundle.finish()?;
        link.stay(control)?;
        let kept = match unpacked {
            Ok(bundle) => {
                link.send(&Message::Ready, control)?;
                if link.receive(control, control.patience)? != Message::Keep {
                    return Err(Stop::Confused);
                }
                self.commit(control)?;
                library.keep(bundle)
            }
            Err(reason) => Err(reason),
        };
        let receipt = Message::Receipt {
            saved: kept.is_ok(),
        };
        if link.send(&receipt, control).is_ok() {
            link.hang_up(control);
        }
        match kept {
            Ok(recording) => Ok(ReceiveStep::Saved { recording }),
            Err(reason) => {
                control.check()?;
                Ok(ReceiveStep::Failed { reason })
            }
        }
    }
}

fn decline(mut link: link::Link<ServerConnection>, control: &Control) -> Result<ReceiveStep, Stop> {
    link.send(&Message::Answer { accepted: false }, control)?;
    link.hang_up(control);
    Ok(ReceiveStep::Declined)
}

/// The announced bytes of one bundle, read off the connection without touching what follows them.
struct Incoming<'a, F> {
    link: &'a mut link::Link<ServerConnection>,
    control: &'a Control,
    received: u64,
    total: u64,
    stop: Option<Stop>,
    show: F,
}

impl<F: Fn(u64)> Incoming<'_, F> {
    /// Takes in what is left of a refused bundle, so that the phone can read the receipt. A broken
    /// connection is the better explanation when it is what made the bundle unreadable.
    fn finish(mut self) -> Result<(), Stop> {
        let mut ignored = vec![0; 65_536];
        while self.stop.is_none() && self.received < self.total {
            let _ = self.read(&mut ignored);
        }
        self.stop.map_or(Ok(()), Err)
    }
}

impl<F: Fn(u64)> Read for Incoming<'_, F> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let left = usize::try_from(self.total - self.received).unwrap_or(usize::MAX);
        let room = output.len().min(left);
        if room == 0 {
            return Ok(0);
        }
        let count = self
            .link
            .read(&mut output[..room], self.control)
            .map_err(|stop| {
                self.stop = Some(stop);
                io::Error::other(stop.reason())
            })?;
        self.received += count as u64;
        (self.show)(self.received);
        Ok(count)
    }
}

impl Receiver {
    pub(crate) const fn new(place: Place) -> Self {
        Self {
            place,
            open: Mutex::new(None),
        }
    }

    fn wait(&self) -> MutexGuard<'_, Option<Wait>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts waiting for phones. Asking again while waiting returns the same wait.
    pub(crate) fn start(&self, library: Shelf) -> Result<ReceiveStatus, String> {
        let mut wait = self.wait();
        if let Some(wait) = wait.as_ref() {
            return Ok(wait.desk.status());
        }
        let occupied = |error: io::Error| {
            format!("받을 준비를 하지 못했습니다. 다른 Seamone이 받는 중인지 확인하세요. {error}")
        };
        let listener =
            TcpListener::bind((self.place.address, self.place.port)).map_err(occupied)?;
        listener.set_nonblocking(true).map_err(occupied)?;
        let port = listener.local_addr().map_err(occupied)?.port();
        let name = device_name();
        let beacon = Beacon::open(self.place, port, name.clone()).map_err(occupied)?;
        let config = link::server_config()?;
        let desk = Arc::new(Desk {
            name,
            place: self.place,
            #[cfg(any(test, feature = "test-support"))]
            port,
            open: AtomicBool::new(true),
            visitor: Mutex::new(None),
        });
        let attending = Arc::clone(&desk);
        let thread = thread::Builder::new()
            .name("handoff-desk".into())
            .spawn(move || attending.attend(&listener, &beacon, &config, &library))
            .map_err(|error| error.to_string())?;
        let status = desk.status();
        *wait = Some(Wait { desk, thread });
        Ok(status)
    }

    pub(crate) fn status(&self) -> Option<ReceiveStatus> {
        self.wait().as_ref().map(|wait| wait.desk.status())
    }

    pub(crate) fn answer(&self, session: &str, accepted: bool) -> Result<(), String> {
        self.wait()
            .as_ref()
            .ok_or("휴대폰에서 받기를 이미 그만뒀습니다.")?
            .desk
            .answer(session, accepted)
    }

    /// Stops waiting, cancels a transfer in progress and frees the port before returning. A
    /// recording that is already being saved is saved first, and the returned last status names it.
    pub(crate) fn stop(&self) -> Option<ReceiveStatus> {
        let Wait { desk, thread } = self.wait().take()?;
        desk.open.store(false, Ordering::SeqCst);
        if let Some(visitor) = desk.visitor().as_ref() {
            visitor.control.cancel();
        }
        let _ = thread.join();
        Some(desk.status())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn port(&self) -> Option<u16> {
        self.wait().as_ref().map(|wait| wait.desk.port)
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nearby::PATIENCE;
    use seamone_core::handoff::AudioIdentity;

    const CODE: &str = "012345";

    struct Visited {
        desk: Desk,
        control: Arc<Control>,
        offer: Offer,
    }

    impl Visited {
        fn new() -> Self {
            let desk = Desk {
                name: "서재 맥".into(),
                place: Place::loopback(0),
                port: 0,
                open: AtomicBool::new(true),
                visitor: Mutex::new(None),
            };
            let control = Arc::new(Control::new(PATIENCE));
            desk.welcome(&control, "휴대폰".into(), CODE.into());
            Self {
                desk,
                control,
                offer: Offer {
                    title: "회의".into(),
                    audio: AudioIdentity {
                        sha256: [0; 32],
                        samples: 1,
                    },
                    lines: 0,
                    content_length: 100,
                },
            }
        }

        fn present(&self) {
            self.desk.present(CODE.into(), &self.offer, 100);
        }

        fn answer(&self, accepted: bool) -> Result<(), String> {
            self.desk.answer(&self.control.session, accepted)
        }

        fn step(&self) -> ReceiveStep {
            self.desk.status().visit.unwrap().step
        }

        /// No later report from the transfer's own thread may bring the buttons back.
        fn assert_over(&self, step: &ReceiveStep) {
            assert_eq!(self.step(), *step);
            for accepted in [false, true] {
                assert!(self.answer(accepted).is_err());
            }
            self.present();
            self.desk.show(ReceiveStep::Receiving {
                received: 1,
                total: 100,
            });
            self.desk.show(ReceiveStep::Failed {
                reason: Stop::Disconnected.reason().into(),
            });
            assert_eq!(self.step(), *step);
            assert!(self.answer(false).is_err());
        }
    }

    #[test]
    fn a_refusal_is_final_before_the_phone_hears_of_it() {
        for named in [false, true] {
            let visited = Visited::new();
            if named {
                visited.present();
            }
            visited.answer(false).unwrap();
            assert_eq!(visited.control.answer(), Some(false));
            visited.assert_over(&ReceiveStep::Declined);
        }
    }

    #[test]
    fn an_accepted_offer_can_be_cancelled_once() {
        let visited = Visited::new();
        visited.present();
        visited.answer(true).unwrap();
        assert!(visited.answer(true).is_err());
        visited.answer(false).unwrap();
        assert!(!visited.control.is_open());
        visited.assert_over(&ReceiveStep::Cancelled);
    }

    #[test]
    fn of_many_refusals_at_the_same_moment_one_succeeds() {
        for _ in 0..200 {
            let visited = Visited::new();
            visited.present();
            let refused = thread::scope(|scope| {
                let refusing = [(); 4].map(|()| scope.spawn(|| visited.answer(false).is_ok()));
                refusing.map(|refusal| refusal.join().unwrap())
            });
            assert_eq!(refused.into_iter().filter(|refused| *refused).count(), 1);
        }
    }
}
