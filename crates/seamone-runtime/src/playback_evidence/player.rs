//! One service owns one current output session and its immutable review scope.

use super::output::Stream;
use seamone_core::{
    playback::{Action, Status},
    review::Request,
};
use std::sync::Arc;
use uuid::Uuid;

pub(super) enum Scope {
    Review { segment: String, revision: u64 },
    Preview(super::preview::Clock),
}

struct Session {
    id: String,
    scope: Scope,
    output: Stream,
}

enum SessionState {
    Idle,
    Loaded(Session),
    Failed(String),
}

#[cfg(test)]
type OutputFactory = Box<dyn Fn(Arc<[f32]>, u64) -> Result<Stream, String> + Send>;

enum Device {
    Platform,
    #[cfg(any(test, feature = "test-support"))]
    Fake,
    #[cfg(test)]
    Testing(OutputFactory),
}

pub(super) struct Player {
    session: SessionState,
    device: Device,
}

impl Player {
    pub(super) fn new() -> Self {
        Self {
            session: SessionState::Idle,
            device: Device::Platform,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn fake() -> Self {
        Self {
            session: SessionState::Idle,
            device: Device::Fake,
        }
    }

    #[cfg(test)]
    pub(super) fn with_output(output: OutputFactory) -> Self {
        Self {
            session: SessionState::Idle,
            device: Device::Testing(output),
        }
    }

    pub(super) fn load(
        &mut self,
        samples: Vec<f32>,
        origin: u64,
        scope: Scope,
    ) -> Result<String, String> {
        self.session = SessionState::Idle;
        let source: Arc<[f32]> = samples.into();
        let output = match &self.device {
            Device::Platform => Stream::create(source, origin),
            #[cfg(any(test, feature = "test-support"))]
            Device::Fake => Stream::fake(source, origin),
            #[cfg(test)]
            Device::Testing(create) => create(source, origin),
        };
        let output = match output {
            Ok(output) => output,
            Err(error) => {
                self.session = SessionState::Failed(error.clone());
                return Err(error);
            }
        };
        let id = Uuid::new_v4().to_string();
        self.session = SessionState::Loaded(Session {
            id: id.clone(),
            scope,
            output,
        });
        Ok(id)
    }

    pub(super) fn control(&mut self, id: &str, action: Action) -> Result<Status, String> {
        let SessionState::Loaded(session) = &mut self.session else {
            return Err("재생이 바뀌었습니다. 현재 구간을 다시 여세요.".into());
        };
        if session.id != id {
            return Err("재생이 바뀌었습니다. 현재 구간을 다시 여세요.".into());
        }
        let command = match (&session.scope, action) {
            (Scope::Preview(clock), Action::Seek { at }) => Action::Seek {
                at: clock.output_position(at)?,
            },
            _ => action,
        };
        session.output.control(command)?;
        Ok(self.status())
    }

    pub(super) fn status(&mut self) -> Status {
        let session = match &mut self.session {
            SessionState::Idle => return Status::default(),
            SessionState::Failed(error) => {
                return Status {
                    state: seamone_core::playback::State::Failed,
                    error: Some(error.clone()),
                    ..Status::default()
                };
            }
            SessionState::Loaded(session) => session,
        };
        let observed = session.output.observation();
        Status {
            session: Some(session.id.clone()),
            state: observed.state,
            position: match &session.scope {
                Scope::Review { .. } => observed.position,
                Scope::Preview(clock) => clock.source_position(observed.position),
            },
            heard: observed.heard,
            error: observed.error,
        }
    }

    pub(super) fn authorizes(&mut self, request: &Request, id: Option<&str>) -> bool {
        let SessionState::Loaded(session) = &mut self.session else {
            return false;
        };
        id == Some(session.id.as_str())
            && matches!(&session.scope, Scope::Review {segment, revision}
                if *segment == request.segment_id && *revision == request.expected_revision)
            && session.output.observation().heard
    }

    pub(super) fn close(&mut self) {
        self.session = SessionState::Idle;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn advance(&mut self, frames: usize) -> Result<(), String> {
        let SessionState::Loaded(session) = &mut self.session else {
            return Err("진행할 재생 session이 없습니다.".into());
        };
        session.output.advance(frames)
    }

    #[cfg(test)]
    pub(super) fn finish(&mut self) -> Result<(), String> {
        let SessionState::Loaded(session) = &mut self.session else {
            return Err("진행할 재생 session이 없습니다.".into());
        };
        session.output.finish()
    }
}
