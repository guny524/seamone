//! 단축키로 시작한 녹음과 그때의 입력칸을 저장과 받아쓰기가 끝날 때까지 연결한다.
mod clean;
#[cfg(any(target_os = "macos", test))]
mod edits;
#[cfg(test)]
mod tests;

use crate::{LibraryService, insert::Inserter};
use seamone_core::{
    capture::Status,
    dictation::{Transcript, joined_text},
    insert::Delivery,
    review::RecordingInfo,
    speech::LanguageChoice,
};
use std::sync::{Mutex, MutexGuard, PoisonError};

#[cfg(any(target_os = "macos", test))]
use edits::Watch;
#[cfg(not(any(target_os = "macos", test)))]
type Watch = ();

type Input = Box<dyn FnOnce(&str, Option<Watch>) -> (Delivery, Option<String>) + Send>;

enum Request {
    Recording { session: String, input: Input },
    Saved { recording: String, input: Input },
}

#[derive(Default)]
pub(crate) struct Keyboard {
    request: Mutex<Option<Request>>,
    cleanup: clean::Cleanup,
    #[cfg(any(target_os = "macos", test))]
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

#[cfg(feature = "test-support")]
impl Keyboard {
    pub(crate) fn with_cleaner(
        engine: impl seamone_asr::Cleaner + Send + 'static,
        timeout: Option<std::time::Duration>,
    ) -> Self {
        Self {
            cleanup: clean::Cleanup::with_engine(engine, timeout),
            ..Self::default()
        }
    }
}

impl Keyboard {
    fn lock(&self) -> MutexGuard<'_, Option<Request>> {
        self.request.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn stop_observing(&self) {
        #[cfg(any(target_os = "macos", test))]
        self.generation
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

    pub(crate) fn start(
        &self,
        inserter: &Inserter,
        start: impl FnOnce() -> Result<Status, String>,
    ) -> Result<Status, String> {
        self.stop_observing();
        let input = prepare(inserter);
        let mut current = self.lock();
        let status = start()?;
        if let Status::Starting { session_id }
        | Status::Recording { session_id, .. }
        | Status::Interrupted { session_id, .. }
        | Status::LimitReached { session_id } = &status
        {
            *current = Some(Request::Recording {
                session: session_id.clone(),
                input,
            });
        }
        Ok(status)
    }

    pub(crate) fn finished(
        &self,
        id: &str,
        result: &Result<Option<RecordingInfo>, String>,
        status: impl FnOnce() -> Status,
    ) {
        let mut current = self.lock();
        if !matches!(current.as_ref(), Some(Request::Recording {session, ..}) if session == id) {
            return;
        }
        match result {
            Ok(Some(info)) => {
                if let Some(Request::Recording { input, .. }) = current.take() {
                    *current = Some(Request::Saved {
                        recording: info.id.clone(),
                        input,
                    });
                }
            }
            Ok(None) => *current = None,
            Err(_) if matches!(status(), Status::Idle | Status::Failed { .. }) => *current = None,
            Err(_) => {}
        }
    }

    fn take(&self, id: &str) -> Result<Input, String> {
        let mut current = self.lock();
        if matches!(current.as_ref(), Some(Request::Saved {recording, ..}) if recording == id)
            && let Some(Request::Saved { input, .. }) = current.take()
        {
            return Ok(input);
        }
        Err("이번 단축키로 저장한 녹음이 아니거나 이미 받아썼습니다.".into())
    }

    pub(crate) fn transcribe(
        &self,
        service: &LibraryService,
        id: &str,
        cleaning: impl FnOnce(),
    ) -> Result<(Transcript, Delivery), String> {
        let insert = self.take(id)?;
        #[cfg(any(target_os = "macos", test))]
        let watch = Some(Watch::new(service, id));
        #[cfg(not(any(target_os = "macos", test)))]
        let watch = None;
        let options = service.dictation_options()?;
        let choice = service.language()?.unwrap_or(LanguageChoice::Auto);
        let segments = transcribe(service, id, &choice)?;
        let recording = service.store()?.recording(id)?;
        let raw = joined_text(
            segments.iter().map(|segment| segment.text.as_str()),
            recording.language.as_ref(),
        );
        let text = self
            .cleanup
            .choose(raw, &choice, options.verbatim, cleaning);
        service.store()?.save_dictation(id, &text)?;
        let (delivery, app) = insert(text.text(), watch.filter(|_| options.collect_edits));
        if let Err(error) = service
            .store()
            .and_then(|store| store.save_delivery(id, delivery, app.as_deref()))
        {
            eprintln!("받아쓰기 입력 결과를 보관함에 저장하지 못했습니다. {error}");
        }
        Ok((text, delivery))
    }
}

fn transcribe(
    service: &LibraryService,
    id: &str,
    choice: &LanguageChoice,
) -> Result<Vec<seamone_core::review::Segment>, String> {
    #[cfg(any(test, feature = "test-support"))]
    if matches!(service.inserter, Inserter::Fake) {
        let mut engine =
            seamone_asr::FakeTranscriber::new().with_texts(vec!["회의를 시작합니다".into()]);
        return crate::inference::with_engine(
            service,
            id,
            choice,
            &mut engine,
            "test",
            "keyboard-v1",
        );
    }
    crate::inference::transcribe_in(service, id, choice)
}

fn prepare(inserter: &Inserter) -> Input {
    match inserter {
        #[cfg(target_os = "macos")]
        Inserter::Native => native().unwrap_or_else(|| Box::new(|_, _| (Delivery::NoField, None))),
        #[cfg(not(target_os = "macos"))]
        Inserter::Native => Box::new(|text, _| (Inserter::Native.deliver(text), None)),
        #[cfg(any(test, feature = "test-support"))]
        Inserter::Fake => Box::new(|text, _| {
            let delivery = Inserter::Fake.deliver(text);
            (
                delivery,
                (delivery == Delivery::Inserted).then(|| "시험 입력기".into()),
            )
        }),
    }
}

#[cfg(target_os = "macos")]
fn native() -> Option<Input> {
    use crate::insert::macos::Mac;
    use seamone_core::insert::{Target, deliver_to, remember};
    use std::sync::mpsc;

    let (send, receive) = mpsc::channel::<(String, Option<Watch>)>();
    let (ready, started) = mpsc::sync_channel(0);
    let (report, result) = mpsc::sync_channel(0);
    std::thread::Builder::new()
        .name("seamone-dictation-field".into())
        .spawn(move || {
            let mut field = Mac::new();
            let original = remember(&mut field);
            if ready.send(()).is_err() {
                return;
            }
            let Ok((text, watch)) = receive.recv() else {
                return;
            };
            let observe = watch.and_then(|watch| {
                let id = field.identity()?;
                watch.before(&mut field, id, &text)
            });
            let delivery = deliver_to(&mut field, &original, &text);
            let app = match delivery {
                Delivery::Inserted | Delivery::Pasted => field.application(),
                _ => None,
            };
            if report.send((delivery, app)).is_ok()
                && let Some(mut edits) = observe
            {
                while edits.sample(&mut field, delivery) {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
        })
        .ok()?;
    started.recv().ok()?;
    Some(Box::new(move |text, watch| {
        if send.send((text.to_owned(), watch)).is_err() {
            return (Delivery::Failed, None);
        }
        result.recv().unwrap_or((Delivery::Failed, None))
    }))
}
