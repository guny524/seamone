//! The phone's side: find desktops, compare digits, then stream the selected recording.

use super::{Control, PERSON, Place, Stop, device_name, discovery, link};
use crate::outgoing_handoff::HandoffStream;
use seamone_core::nearby::{Desktop, Message, SendStatus, SendStep};
use std::{
    io::Read,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Instant,
};

const CHUNK_BYTES: usize = 65_536;

pub(crate) struct Sender {
    place: Place,
    found: Mutex<Vec<discovery::Found>>,
    current: Mutex<Option<Arc<Delivery>>>,
}

struct Delivery {
    control: Control,
    step: Mutex<SendStep>,
}

impl Delivery {
    fn step(&self) -> MutexGuard<'_, SendStep> {
        self.step.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn show(&self, step: SendStep) {
        *self.step() = step;
    }

    /// Fails once the desktop may be keeping the recording, and the status says so by then.
    fn cancel(&self) -> Result<(), String> {
        let _step = self.step();
        if self.control.cancel() {
            Ok(())
        } else {
            Err("데스크톱이 이미 저장하기 시작해 취소할 수 없습니다.".into())
        }
    }

    /// Gives up the right to cancel, unless the person has used it.
    fn commit(&self) -> Result<(), Stop> {
        let mut step = self.step();
        if !self.control.commit() {
            return Err(Stop::Cancelled);
        }
        *step = SendStep::Saving;
        Ok(())
    }

    fn status(&self) -> SendStatus {
        SendStatus {
            session: self.control.session.clone(),
            step: self.step().clone(),
        }
    }
}

impl Sender {
    pub(crate) const fn new(place: Place) -> Self {
        Self {
            place,
            found: Mutex::new(Vec::new()),
            current: Mutex::new(None),
        }
    }

    pub(crate) fn find(&self) -> Result<Vec<Desktop>, String> {
        let networks = (self.place.networks)();
        let found = discovery::find(&self.place.doors(&networks)?, &networks)?;
        let desktops = found.iter().map(|found| found.desktop.clone()).collect();
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = found;
        Ok(desktops)
    }

    fn current(&self) -> MutexGuard<'_, Option<Arc<Delivery>>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts one delivery to a desktop the last search listed.
    pub(crate) fn start(&self, desktop: &str, bundle: HandoffStream) -> Result<SendStatus, String> {
        let address = self
            .found
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|found| found.desktop.id == desktop)
            .map(|found| found.address)
            .ok_or("찾은 목록에 없는 데스크톱입니다. 다시 찾으세요.")?;
        if !self.place.reaches(address.ip()) {
            return Err(
                "이제 같은 네트워크에 있지 않은 데스크톱입니다. 네트워크를 확인하고 다시 찾으세요."
                    .into(),
            );
        }
        let mut current = self.current();
        if current
            .as_ref()
            .is_some_and(|delivery| !delivery.status().step.is_over())
        {
            return Err("다른 녹음을 보내는 중입니다. 끝나거나 취소한 뒤 다시 보내세요.".into());
        }
        let delivery = Arc::new(Delivery {
            control: Control::new(self.place.patience),
            step: Mutex::new(SendStep::Connecting),
        });
        let status = delivery.status();
        let running = Arc::clone(&delivery);
        thread::Builder::new()
            .name("handoff-send".into())
            .spawn(move || {
                let end = deliver(&running, address, bundle).unwrap_or_else(|stop| match stop {
                    Stop::Cancelled => SendStep::Cancelled,
                    other => SendStep::Failed {
                        reason: other.reason().into(),
                    },
                });
                running.show(end);
            })
            .map_err(|error| error.to_string())?;
        *current = Some(delivery);
        Ok(status)
    }

    /// Records that both screens show the same digits, which lets the phone name the recording.
    pub(crate) fn confirm(&self, session: &str) -> Result<(), String> {
        let current = self.current();
        let delivery = named(current.as_ref(), session)?;
        if !matches!(delivery.status().step, SendStep::Comparing { .. }) {
            return Err("지금은 번호를 확인하는 단계가 아닙니다.".into());
        }
        delivery.control.decide(true);
        Ok(())
    }

    pub(crate) fn cancel(&self, session: &str) -> Result<(), String> {
        named(self.current().as_ref(), session)?.cancel()
    }

    pub(crate) fn status(&self) -> Option<SendStatus> {
        self.current().as_ref().map(|delivery| delivery.status())
    }

    /// A recording the desktop was told to keep is still kept.
    pub(crate) fn close(&self) {
        if let Some(delivery) = self.current().as_ref() {
            delivery.control.cancel();
        }
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.close();
    }
}

fn named<'a>(
    current: Option<&'a Arc<Delivery>>,
    session: &str,
) -> Result<&'a Arc<Delivery>, String> {
    current
        .filter(|delivery| delivery.control.session == session)
        .ok_or_else(|| "이미 다른 전송으로 바뀌었습니다.".into())
}

fn deliver(
    delivery: &Delivery,
    address: SocketAddr,
    mut bundle: HandoffStream,
) -> Result<SendStep, Stop> {
    let control = &delivery.control;
    let (mut link, code) = link::call(address, device_name(), control)?;
    delivery.show(SendStep::Comparing { code: code.clone() });
    let deadline = Instant::now() + PERSON;
    while control.answer().is_none() {
        match link.poll(control)? {
            None if Instant::now() < deadline => {}
            None => return Err(Stop::Silent),
            Some(Message::Answer { accepted: false }) => return Ok(SendStep::Declined),
            Some(_) => return Err(Stop::Confused),
        }
    }

    delivery.show(SendStep::Waiting { code });
    link.send(&Message::Offer(bundle.offer()), control)?;
    match link.receive(control, PERSON)? {
        Message::Answer { accepted: true } => {}
        Message::Answer { accepted: false } => return Ok(SendStep::Declined),
        _ => return Err(Stop::Confused),
    }

    let total = bundle.content_length();
    let mut sent = 0;
    let mut buffer = vec![0; CHUNK_BYTES];
    loop {
        delivery.show(SendStep::Sending { sent, total });
        let count = match bundle.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) => {
                return Ok(SendStep::Failed {
                    reason: error.to_string(),
                });
            }
        };
        link.write_all(&buffer[..count], control)?;
        sent += count as u64;
    }
    link.flush(control)?;

    match link.receive(control, control.patience)? {
        Message::Ready => delivery.commit()?,
        Message::Receipt { saved: false } => return Ok(not_saved()),
        _ => return Err(Stop::Confused),
    }
    let receipt = link
        .send(&Message::Keep, control)
        .and_then(|()| link.receive(control, control.patience));
    match receipt {
        Ok(Message::Receipt { saved: true }) => Ok(SendStep::Saved),
        Ok(Message::Receipt { saved: false }) => Ok(not_saved()),
        _ => Err(Stop::Unconfirmed),
    }
}

fn not_saved() -> SendStep {
    SendStep::Failed {
        reason: "데스크톱이 녹음을 저장하지 못했습니다. 데스크톱 화면에서 이유를 확인하세요."
            .into(),
    }
}
