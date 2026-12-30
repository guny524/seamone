//! 정리기는 후보만 만든다. 응답을 기다리는 쪽에서 한 번 고른 글만 입력과 보관에 쓴다.
use seamone_asr::{CleanError, Cleaner};
use seamone_core::{
    cleanup::{Outcome, check},
    dictation::Transcript,
    speech::LanguageChoice,
};
use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

type Engine = Arc<Mutex<Box<dyn Cleaner + Send>>>;

#[derive(Default)]
pub(super) struct Cleanup {
    engine: Option<Engine>,
    timeout: Option<Duration>,
}

impl Cleanup {
    pub(super) fn choose(
        &self,
        raw: String,
        language: &LanguageChoice,
        verbatim: bool,
        started: impl FnOnce(),
    ) -> Transcript {
        let result = if raw.trim().is_empty() {
            Err(Outcome::Empty)
        } else if verbatim {
            Err(Outcome::Verbatim)
        } else if let Some(engine) = &self.engine {
            started();
            let hint = match language {
                LanguageChoice::Auto => None,
                LanguageChoice::Fixed(language) => Some(language.code()),
            };
            candidate(Arc::clone(engine), raw.clone(), hint, self.timeout).and_then(|text| {
                check(&raw, &text).map_err(|_| Outcome::Rejected)?;
                Ok(text)
            })
        } else {
            Err(Outcome::Unavailable)
        };
        let (cleaned, outcome) = match result {
            Ok(text) => (Some(text), Outcome::Cleaned),
            Err(reason) => (None, reason),
        };
        Transcript {
            raw,
            cleaned,
            outcome,
        }
    }
}

fn candidate(
    engine: Engine,
    raw: String,
    hint: Option<&'static str>,
    timeout: Option<Duration>,
) -> Result<String, Outcome> {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("seamone-clean".into())
        .spawn(move || {
            let result = engine
                .try_lock()
                .map_err(|_| CleanError::Failed)
                .and_then(|mut cleaner| cleaner.clean(&raw, hint));
            let _ = send.send(result);
        })
        .map_err(|_| Outcome::Failed)?;
    let response = match timeout {
        Some(duration) => receive
            .recv_timeout(duration)
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => Outcome::TimedOut,
                mpsc::RecvTimeoutError::Disconnected => Outcome::Failed,
            })?,
        None => receive.recv().map_err(|_| Outcome::Failed)?,
    };
    response.map_err(|error| match error {
        CleanError::Unavailable => Outcome::Unavailable,
        CleanError::Truncated => Outcome::Truncated,
        CleanError::Failed => Outcome::Failed,
    })
}

#[cfg(test)]
impl Cleanup {
    pub(super) fn with_engine(
        engine: impl Cleaner + Send + 'static,
        timeout: Option<Duration>,
    ) -> Self {
        Self {
            engine: Some(Arc::new(Mutex::new(Box::new(engine)))),
            timeout,
        }
    }
}
