//! 기기 안 보관함의 작업 경계, 저장과 검수 증거는 `LibraryService`를 거친다.
//!
//! A library is available through its service.
//! ```compile_fail,E0603
//! use seamone_runtime::store::Store;
//! ```
//! ```
//! use seamone_runtime::LibraryService as Store;
//! ```
//!
//! Storage is not exported at the crate root.
//! ```compile_fail,E0432
//! use seamone_runtime::Store;
//! ```
//! ```
//! use seamone_runtime::LibraryService as Store;
//! ```
//!
//! Audio storage stays inside the runtime.
//! ```compile_fail,E0603
//! use seamone_runtime::audio::AudioLibrary;
//! ```
//! ```
//! use seamone_runtime::LibraryService as AudioLibrary;
//! ```
//!
//! A raw connection is not exported.
//! ```compile_fail,E0432
//! use seamone_runtime::Connection;
//! ```
//! ```
//! use seamone_runtime::LibraryService as Connection;
//! ```
//!
//! Callers submit reviews through the service.
//! ```compile_fail,E0624
//! use seamone_runtime::LibraryService;
//! use seamone_core::review::Request;
//! fn review(service: &LibraryService, request: &Request) {
//!     let _ = service.store().unwrap().mutate(request);
//! }
//! ```
//! ```
//! use seamone_runtime::LibraryService;
//! use seamone_core::review::Request;
//! fn review(service: &LibraryService, request: &Request) {
//!     let _ = service.review(request, None);
//! }
//! ```
mod access;
mod audio;
mod audio_ingest;
#[cfg(test)]
mod audio_input_tests;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod capture;
#[cfg(any(
    test,
    feature = "test-support",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
))]
mod handoff;
mod inference;
mod insert;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod keyboard;
#[cfg(any(test, target_os = "android", target_os = "ios"))]
mod mobile_playback;
mod nearby;
mod normalize;
mod outgoing_handoff;
mod playback_evidence;
mod store;
#[cfg(test)]
mod store_tests;
#[cfg(feature = "test-support")]
pub mod test_support;
mod training;
mod write_guard;

use base64::{Engine, engine::general_purpose::STANDARD};
pub use outgoing_handoff::HandoffStream;
use seamone_core::{
    capture::Status,
    error_marks::{ErrorMark, ErrorMarkBatch, ErrorMarkPage},
    nearby::{Desktop, SendStatus},
    review::{
        Error, LibraryPage, PlaybackReply, RecordingInfo, Request, SampleRange, Segment,
        SegmentPage,
    },
};
use std::{
    fs::File,
    io::Read,
    path::Path,
    sync::{Mutex, MutexGuard},
};
use store::Store;
pub use training::LocalTrainer;

/// Whether this target supports native microphone capture.
pub const CAPTURE_SUPPORTED: bool = cfg!(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
));

macro_rules! evidence_example {
    ($description:literal, $kind:literal, $body:literal) => {
        concat!(
            $description,
            "\n",
            "```",
            $kind,
            "\n",
            "# #[path = r#\"",
            env!("CARGO_MANIFEST_DIR"),
            "/src\"#] mod components {\n",
            "# pub(super) mod audio;\n",
            "# pub(super) mod normalize;\n",
            "# pub(super) mod audio_ingest;\n",
            "# pub(super) mod handoff;\n",
            "# pub(super) mod playback_evidence;\n",
            "# pub(super) mod store;\n",
            "# pub(super) mod write_guard;\n",
            $body,
            "\n# }\n# use components::*;\n# fn main() {}\n",
            "```",
            "\n"
        )
    };
}

/// Owns recording, device playback evidence, verified revisions and local work.
#[doc = evidence_example!("A sibling submits only the immutable request authorized by runtime output.", "compile_fail,E0308", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = store.mutate(request);\n}\n}")]
#[doc = evidence_example!("A sibling submits only the immutable request authorized by runtime output.", "", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = store.mutate(playbacks.authorize_review(request, Some(&session)).unwrap());\n}\n}")]
#[doc = evidence_example!("A sibling cannot construct private request authority.", "compile_fail,E0451", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = super::playback_evidence::PlaybackProof { request };\n}\n}")]
#[doc = evidence_example!("A sibling cannot construct private request authority.", "", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = playbacks.authorize_review(request, Some(&session)).unwrap();\n}\n}")]
#[doc = evidence_example!("A sibling cannot construct proof-free authorization.", "compile_fail,E0451", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = super::playback_evidence::AuthorizedReview { authority: todo!() };\n}\n}")]
#[doc = evidence_example!("A sibling cannot construct proof-free authorization.", "", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = playbacks.authorize_review(request, Some(&session)).unwrap();\n}\n}")]
#[doc = evidence_example!("Playback state has no default proof constructor.", "compile_fail,E0599", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = super::playback_evidence::Playbacks::default();\n}\n}")]
#[doc = evidence_example!("Playback state has no default proof constructor.", "", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = super::playback_evidence::Playbacks::new();\n}\n}")]
#[doc = evidence_example!("Only the output module can construct a played run.", "compile_fail,E0603", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = super::playback_evidence::output::renderer::PlayedRun { start: 0, end: 16 };\n}\n}")]
#[doc = evidence_example!("Only the output module can construct a played run.", "", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = playbacks.status().unwrap();\n}\n}")]
#[doc = evidence_example!("Only the output module can construct or mutate listening coverage.", "compile_fail,E0603", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = super::playback_evidence::output::heard::Heard { len: 16, runs: vec![0..16], broken: false };\n}\n}")]
#[doc = evidence_example!("Only the output module can construct or mutate listening coverage.", "", "mod sibling {\nfn checked(store: &mut super::store::Store, request: &seamone_core::review::Request) {\nlet playbacks = super::playback_evidence::Playbacks::new();\nlet session = playbacks.prepare_review(&*store, &request.segment_id, request.expected_revision).unwrap().session;\nlet _ = playbacks.status().unwrap();\n}\n}")]
#[doc = evidence_example!("A sibling receives only completed writes and cannot retain a private SQL permit.", "compile_fail,E0603", "mod sibling {\nfn checked(connection: &rusqlite::Transaction<'_>) {\nlet _: Option<super::write_guard::WritePermit<'_>> = None;\n}\n}")]
#[doc = evidence_example!("A sibling receives only completed writes and cannot retain a private SQL permit.", "", "mod sibling {\nfn checked(connection: &rusqlite::Transaction<'_>) {\nlet writes = super::write_guard::WriteAccess::attach(connection).unwrap();\nlet _: () = writes.clear_verification(connection, Vec::new()).unwrap();\n}\n}")]
pub struct LibraryService {
    store: std::sync::Arc<Mutex<Store>>,
    progress: inference::Progress,
    background: crate::training::BackgroundWork,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    recorder: crate::capture::Recorder,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    keyboard: keyboard::Keyboard,
    listening: playback_evidence::Playbacks,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    mobile_preview: Option<mobile_playback::Preview>,
    sender: nearby::Sender,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    receiver: nearby::Receiver,
    inserter: insert::Inserter,
}

/// 지금 보관함에서 확인한 원문과 확정한 정리본. 검수용 IPC에서는 만들거나 보내지 않는다.
#[derive(Debug)]
pub struct EligibleCleanup {
    original: String,
    edited: String,
    language: seamone_core::speech::Language,
}

impl EligibleCleanup {
    #[must_use]
    pub fn original(&self) -> &str {
        &self.original
    }

    #[must_use]
    pub fn edited(&self) -> &str {
        &self.edited
    }

    #[must_use]
    pub const fn language(&self) -> &seamone_core::speech::Language {
        &self.language
    }
}

impl LibraryService {
    fn new(store: Store) -> Self {
        let store = std::sync::Arc::new(Mutex::new(store));
        let background = crate::training::BackgroundWork::new(&store, None);
        Self {
            store,
            progress: inference::Progress::default(),
            background,
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            recorder: crate::capture::Recorder::default(),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            keyboard: keyboard::Keyboard::default(),
            #[cfg(test)]
            listening: playback_evidence::Playbacks::fake(),
            #[cfg(not(test))]
            listening: playback_evidence::Playbacks::new(),
            #[cfg(any(target_os = "android", target_os = "ios"))]
            mobile_preview: if cfg!(test) {
                None
            } else {
                Some(mobile_playback::Preview::default())
            },
            sender: nearby::Sender::new(nearby::Place::usual()),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            receiver: nearby::Receiver::new(nearby::Place::usual()),
            inserter: insert::Inserter::Native,
        }
    }
    fn store(&self) -> Result<MutexGuard<'_, Store>, String> {
        self.store
            .lock()
            .map_err(|_| "보관함을 다시 여세요.".into())
    }

    /// # Errors
    /// 현재 조각이나 revision이 없거나 음성, 출력 장치, 장치 지연을 읽지 못하면 오류를 돌려준다
    pub fn playback(&self, id: &str, revision: u64) -> Result<PlaybackReply, String> {
        let store = self.store()?;
        self.listening.prepare_review(store, id, revision)
    }

    /// # Errors
    /// session이나 위치가 유효하지 않거나 장치 조작이 실패하면 오류를 돌려준다
    pub fn control_playback(
        &self,
        session: &str,
        action: seamone_core::playback::Action,
    ) -> Result<seamone_core::playback::Status, String> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let Some(preview) = &self.mobile_preview {
            return preview.control(session, action);
        }
        self.listening.control(session, action)
    }

    /// # Errors
    /// 재생 상태 lock을 얻지 못하면 오류를 돌려준다
    pub fn playback_status(&self) -> Result<seamone_core::playback::Status, String> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let Some(preview) = &self.mobile_preview {
            return preview.status();
        }
        self.listening.status()
    }

    /// # Errors
    /// 녹음 revision, 재생 범위나 원본이 유효하지 않거나 장치를 열지 못하면 오류를 돌려준다
    pub fn play_recording(
        &self,
        id: &str,
        revision: u64,
        range: SampleRange,
    ) -> Result<seamone_core::playback::Status, String> {
        self.preview_at_speed(
            id,
            revision,
            range,
            seamone_core::playback::PreviewSpeed::Normal,
        )
    }

    /// 검수 증거를 발급하지 않는 미리듣기다. 위치와 이동의 단위는 원본의 샘플이다.
    /// # Errors
    /// 원본이나 녹음 버전, 구간이 바뀌었거나 장치를 열지 못한 경우 오류를 반환한다.
    pub fn preview_at_speed(
        &self,
        id: &str,
        revision: u64,
        range: SampleRange,
        speed: seamone_core::playback::PreviewSpeed,
    ) -> Result<seamone_core::playback::Status, String> {
        let store = self.store()?;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let Some(preview) = &self.mobile_preview {
            let recording = store.recording(id)?;
            if recording.revision != revision {
                return Err(Error::StaleRevision.to_string());
            }
            let wav = store.audio.range_wav(id, range, recording.samples)?;
            drop(store);
            return preview.start(&wav, range, speed);
        }
        self.listening
            .play_recording(store, id, revision, range, speed)
    }

    /// # Errors
    /// 재생 증거, revision, 검수 전이, 전사문이 유효하지 않거나 저장에 실패하면 오류를 돌려준다
    pub fn review(&self, request: &Request, proof: Option<&str>) -> Result<Segment, String> {
        if let Some(replayed) = self.store()?.replay(request)? {
            return Ok(replayed);
        }
        let authorized = self.listening.authorize_review(request, proof);
        let mut store = self.store()?;
        if let Some(replayed) = store.replay(request)? {
            return Ok(replayed);
        }
        let saved = store.mutate(authorized?)?;
        drop(store);
        if saved.verified.is_some() {
            self.background.notify();
        }
        Ok(saved)
    }
}

impl LibraryService {
    /// # Errors
    /// 보관함 경로 생성, DB 열기나 migration이 실패하면 오류를 돌려준다
    pub fn open(root: &Path) -> Result<Self, String> {
        Store::open(root).map(Self::new)
    }

    #[must_use]
    pub const fn inference_available() -> bool {
        inference::available()
    }

    /// # Errors
    /// 보관함 lock이나 녹음 목록 조회가 실패하면 오류를 돌려준다
    pub fn library(&self) -> Result<LibraryPage, String> {
        self.store()?.library(Self::inference_available())
    }

    /// # Errors
    /// 단축키 녹음이 아니거나 정리 결과를 읽지 못하면 오류를 돌려준다.
    pub fn cleanup_label(&self, id: &str) -> Result<seamone_core::dictation::CleanupLabel, String> {
        self.store()?.cleanup_label(id)
    }

    /// # Errors
    /// 녹음이나 원문, 정리본이 바뀌었거나 원문을 확인하지 않고 확정하려고 하면 거절한다.
    pub fn save_cleanup(
        &self,
        request: &seamone_core::dictation::SaveCleanup,
    ) -> Result<seamone_core::dictation::CleanupLabel, String> {
        self.store()?.save_cleanup(request)
    }

    /// # Errors
    /// 지정한 정리본과 현재 녹음, 원문 전체의 확정본이 일치하지 않으면 학습 자료를 주지 않는다.
    pub fn eligible_cleanup(&self, id: &str, revision: u64) -> Result<EligibleCleanup, String> {
        let (original, edited, language) = self.store()?.eligible_cleanup(id, revision)?;
        Ok(EligibleCleanup {
            original,
            edited,
            language,
        })
    }
    /// # Errors
    /// 보관함 lock이나 해당 녹음의 조각 조회가 실패하면 오류를 돌려준다
    pub fn segments(&self, id: &str, offset: u32) -> Result<SegmentPage, String> {
        self.store()?.segment_page(id, offset)
    }
    /// # Errors
    /// 보관함 lock이나 해당 녹음의 오류 구간 조회가 실패하면 오류를 돌려준다
    pub fn error_marks(&self, id: &str, offset: u32) -> Result<ErrorMarkPage, String> {
        self.store()?.error_mark_page(id, offset)
    }
    /// # Errors
    /// 오류 구간, 녹음 revision이 유효하지 않거나 저장에 실패하면 오류를 돌려준다
    pub fn save_error_mark(&self, mark: &ErrorMark) -> Result<(), String> {
        self.store()?.save_error_mark(mark)
    }
    /// # Errors
    /// batch나 오류 구간, 녹음 revision이 유효하지 않거나 저장에 실패하면 오류를 돌려준다
    pub fn save_error_marks(&self, batch: &ErrorMarkBatch) -> Result<(), String> {
        self.store()?.save_error_marks(batch)
    }
    /// # Errors
    /// 보관함 lock이나 안내 확인 설정 저장이 실패하면 오류를 돌려준다
    pub fn dismiss_info(&self) -> Result<(), String> {
        self.store()?.set_setting("info_seen", "1")
    }
    /// 받아쓰기 언어 설정을 읽는다, 아직 고르지 않았으면 `None` 이고 그동안 받아쓰기는 자동으로 감지한다
    /// # Errors
    /// 보관함 lock이나 설정 조회가 실패하거나 저장된 값이 받아쓸 수 있는 언어 코드가 아니면 오류를 돌려준다
    pub fn language(&self) -> Result<Option<seamone_core::speech::LanguageChoice>, String> {
        self.store()?.chosen_language()
    }
    /// 다음 받아쓰기부터 쓸 언어 설정을 바꾼다, 이미 받아쓴 녹음의 언어는 그대로 둔다
    /// # Errors
    /// 보관함 lock이나 설정 저장이 실패하면 오류를 돌려준다
    pub fn set_language(
        &self,
        choice: &seamone_core::speech::LanguageChoice,
    ) -> Result<(), String> {
        self.store()?.set_setting(
            seamone_core::speech::LanguageChoice::SETTING_KEY,
            choice.setting_value(),
        )
    }
    /// 앱을 열 때 보일 첫 실행 단계, 저장된 단계와 언어를 골랐는지로 고른다(`seamone_core::setup::Step::resume`)
    /// # Errors
    /// 보관함 lock이나 설정 읽기가 실패하거나 저장된 단계를 알 수 없으면 오류를 돌려준다
    pub fn setup_step(&self) -> Result<seamone_core::setup::Step, String> {
        let store = self.store()?;
        Ok(seamone_core::setup::Step::resume(
            store.setup_step()?,
            store.chosen_language()?.is_some(),
        ))
    }
    /// 첫 실행에서 사용자가 넘어간 단계를 저장한다
    /// # Errors
    /// 보관함 lock이나 설정 저장이 실패하면 오류를 돌려준다
    pub fn set_setup_step(&self, step: seamone_core::setup::Step) -> Result<(), String> {
        self.store()?
            .set_setting(seamone_core::setup::Step::SETTING_KEY, step.setting_value())
    }
    /// 마이크와 손쉬운 사용 권한의 지금 상태, 읽기만 하고 운영체제의 묻는 창을 띄우지 않는다
    #[must_use]
    pub fn permissions(&self) -> seamone_core::permission::Permissions {
        seamone_core::permission::Permissions {
            microphone: access::microphone(),
            accessibility: self.inserter.access(),
        }
    }
    /// # Errors
    /// 보관함 lock이나 녹음의 전사문 조회가 실패하면 오류를 돌려준다
    pub fn export_text(&self, id: &str) -> Result<String, String> {
        self.store()?.export_text(id)
    }
    /// # Errors
    /// 녹음 revision이나 재생 범위가 유효하지 않거나 원본 읽기가 실패하면 오류를 돌려준다
    pub fn recording_playback(
        &self,
        id: &str,
        revision: u64,
        range: SampleRange,
    ) -> Result<String, String> {
        let store = self.store()?;
        let recording = store.recording(id)?;
        if recording.revision != revision {
            return Err(Error::StaleRevision.to_string());
        }
        let wav = store.audio.range_wav(id, range, recording.samples)?;
        Ok(STANDARD.encode(wav))
    }
    /// Opens the selected recording revision as one read-only transfer bundle.
    ///
    /// The stream carries the audio and its current transcript. It never carries review decisions,
    /// learning eligibility, library paths or storage IDs. The rows and the file handle are read
    /// under the library lock; hashing and sending happen outside it.
    /// # Errors
    /// 녹음이 없거나 revision, 음성 해시, 길이, 전사가 저장한 원본과 다르면 오류를 돌려준다
    pub fn handoff_bundle(&self, id: &str, revision: u64) -> Result<HandoffStream, String> {
        let selection = {
            let store = self.store()?;
            outgoing_handoff::Selection::read(&store, id)?
        };
        selection.into_bundle(revision)
    }
    /// Asks the local network which desktops are waiting for a recording. Takes about two seconds.
    /// # Errors
    /// 네트워크가 없거나 신호를 보내지 못하면 오류를 돌려준다
    pub fn find_desktops(&self) -> Result<Vec<Desktop>, String> {
        self.sender.find()
    }
    /// Connects to a desktop from the last search. Nothing about the recording is sent until
    /// `confirm_handoff`, and its audio only after the desktop accepts.
    /// # Errors
    /// 찾은 목록에 없는 데스크톱이거나, 다른 전송이 진행 중이거나, 녹음 원본 확인이 실패하면 오류를 돌려준다
    pub fn start_handoff(
        &self,
        desktop: &str,
        id: &str,
        revision: u64,
    ) -> Result<SendStatus, String> {
        self.sender
            .start(desktop, self.handoff_bundle(id, revision)?)
    }
    /// # Errors
    /// 다른 전송이거나 번호를 확인하는 단계가 아니면 오류를 돌려준다
    pub fn confirm_handoff(&self, session: &str) -> Result<(), String> {
        self.sender.confirm(session)
    }
    /// # Errors
    /// 다른 전송이면 오류를 돌려준다
    pub fn cancel_handoff(&self, session: &str) -> Result<(), String> {
        self.sender.cancel(session)
    }
    #[must_use]
    pub fn handoff_status(&self) -> Option<SendStatus> {
        self.sender.status()
    }
    /// Lets phones on the local network find this desktop until `stop_receiving`.
    /// # Errors
    /// 받을 port를 열지 못하거나 암호화 key를 만들지 못하면 오류를 돌려준다
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub fn start_receiving(&self) -> Result<seamone_core::nearby::ReceiveStatus, String> {
        self.receiver.start(nearby::Shelf {
            store: std::sync::Arc::clone(&self.store),
            foreground: std::sync::Arc::clone(&self.background.foreground),
        })
    }
    /// Cancels a transfer in progress and closes the port before returning. A recording that is
    /// already being saved is saved first, and the returned last status names it.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub fn stop_receiving(&self) -> Option<seamone_core::nearby::ReceiveStatus> {
        self.receiver.stop()
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[must_use]
    pub fn receive_status(&self) -> Option<seamone_core::nearby::ReceiveStatus> {
        self.receiver.status()
    }
    /// Accepts or declines the offered recording. Declining while it arrives cancels it.
    /// # Errors
    /// 받기를 그만뒀거나, 다른 전송이거나, 답할 수 있는 단계가 아니면 오류를 돌려준다
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub fn answer_handoff(&self, session: &str, accept: bool) -> Result<(), String> {
        self.receiver.answer(session, accept)
    }
    /// # Errors
    /// 파일 접근, 디코딩, 크기와 길이 검사, 저장에 실패하거나 commit이 취소되면 오류를 돌려준다
    pub fn import_path(
        &self,
        path: &Path,
        can_commit: impl Fn() -> bool,
    ) -> Result<RecordingInfo, String> {
        let library = self.store()?.audio.clone();
        self.import_file(path, library.open_source(path)?, can_commit)
    }
    /// # Errors
    /// 파일 디코딩, 크기와 길이 검사, 저장에 실패하거나 commit이 취소되면 오류를 돌려준다
    pub fn import_file(
        &self,
        source: impl AsRef<Path>,
        input: File,
        can_commit: impl Fn() -> bool,
    ) -> Result<RecordingInfo, String> {
        let _foreground = self.background.foreground.enter();
        let source = source.as_ref();
        let library = self.store()?.audio.clone();
        if source
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("seamone"))
        {
            #[cfg(any(
                test,
                feature = "test-support",
                all(
                    feature = "desktop-whisper",
                    not(any(target_os = "android", target_os = "ios"))
                )
            ))]
            {
                use std::io::Seek;
                if !CAPTURE_SUPPORTED {
                    return Err("Seamone 전송 묶음은 데스크톱에서 열 수 있습니다.".into());
                }
                let mut input = input;
                input.rewind().map_err(|error| error.to_string())?;
                let metadata = input.metadata().map_err(|error| error.to_string())?;
                let file_bytes = metadata.is_file().then_some(metadata.len());
                let bundle = handoff::decode(&library, input, file_bytes, &can_commit)?;
                return self.store()?.save_handoff(bundle, can_commit);
            }
            #[cfg(not(any(
                test,
                feature = "test-support",
                all(
                    feature = "desktop-whisper",
                    not(any(target_os = "android", target_os = "ios"))
                )
            )))]
            return Err(
                "Seamone 전송 묶음은 Whisper가 포함된 데스크톱 설치본에서 열 수 있습니다.".into(),
            );
        }
        let mut audio = audio_ingest::decode(&library, input, &can_commit)?;
        Store::publish_recording(
            &library,
            audio_ingest::display_name(source),
            seamone_core::review::RecordingKind::File,
            &mut audio,
            &can_commit,
            || self.store(),
        )
    }
    /// Spools a document stream to a temporary seekable file, checking for cancellation between blocks.
    /// # Errors
    /// 스트림 복사, 크기와 길이 검사, 디코딩, 저장에 실패하거나 commit이 취소되면 오류를 돌려준다
    pub fn import_stream(
        &self,
        name: String,
        input: impl Read,
        can_commit: impl Fn() -> bool,
    ) -> Result<RecordingInfo, String> {
        let _foreground = self.background.foreground.enter();
        let library = self.store()?.audio.clone();
        let mut scratch = library.scratch_file()?;
        audio::copy_while_active(input, &mut scratch, &can_commit)
            .map_err(|e| format!("가져올 음성을 임시 파일에 복사하지 못했습니다. {e}"))?;
        self.import_file(name, scratch, can_commit)
    }
    /// # Errors
    /// 이 플랫폼에서 엔진을 사용할 수 없거나 모델 읽기와 검증이 실패하면 오류를 돌려준다
    pub fn select_model(&self, path: &Path) -> Result<(), String> {
        inference::select(self, path)
    }
    /// # Errors
    /// 엔진이나 녹음이 없거나 이미 받아썼거나 디코딩, 추론, revision 검사, 저장에 실패하면 오류를 돌려준다
    pub fn transcribe(&self, id: &str) -> Result<Vec<Segment>, String> {
        inference::transcribe(self, id)
    }

    /// 받아쓰는 중에만 인식이 끝난 줄을 반환한다. 시작 위치가 없으면 마지막 한 줄만 보낸다.
    #[must_use]
    pub fn transcription_progress(&self, id: &str, offset: Option<u32>) -> Vec<String> {
        self.progress.lines(id, offset)
    }

    /// 받아쓴 글을 사용자가 보던 입력칸에 넣는다, 넣지 못하면 상태 막대가 복사 단추를 고르도록 그 까닭을 돌려준다
    #[must_use]
    pub fn insert_text(&self, text: &str) -> seamone_core::insert::Delivery {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.keyboard.stop_observing();
        self.inserter.deliver(text)
    }

    #[must_use]
    pub fn capture_status(&self) -> Status {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            self.recorder.status(capture::Origin::Library)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Status::Unavailable
        }
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// # Errors
    /// 마이크 권한, 입력 장치, 설정, 녹음 세션 시작이 실패하면 오류를 돌려준다
    pub fn start_recording(&self) -> Result<Status, String> {
        self.start_input(capture::Origin::Library)
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// 긴 녹음만 일시 정지하거나 다시 시작한다. 일시 정지한 동안의 입력은 버린다.
    /// # Errors
    /// 녹음이 이미 끝났거나 다른 녹음인 경우 오류를 반환한다.
    pub fn pause_recording(&self, id: &str, paused: bool) -> Result<Status, String> {
        self.recorder.pause(id, paused)
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// # Errors
    /// 다른 녹음이 열려 있거나 입력 장치를 시작하지 못하면 오류를 돌려준다
    pub fn start_dictation(&self) -> Result<Status, String> {
        self.keyboard.start(&self.inserter, || {
            self.start_input(capture::Origin::Keyboard)
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[must_use]
    pub fn dictation_status(&self) -> Status {
        self.recorder.status(capture::Origin::Keyboard)
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    fn start_input(&self, origin: capture::Origin) -> Result<Status, String> {
        let library = self.store()?.audio.clone();
        self.recorder
            .start(origin, library, self.background.foreground.enter())
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// # Errors
    /// 녹음 id가 다르거나 입력, 길이 검사, 파일과 DB 저장이 실패하면 오류를 돌려준다
    pub fn finish_recording(&self, id: &str, save: bool) -> Result<Option<RecordingInfo>, String> {
        self.finish_input(capture::Origin::Library, id, save)
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// 단축키로 시작한 녹음만 마친다. 입력 준비 중에 받은 음성이 없으면 저장 요청도 취소로 끝낸다.
    ///
    /// # Errors
    /// 녹음이 다르거나 입력 또는 저장이 실패하면 오류를 돌려준다. 저장할 음성이 남으면 같은 녹음으로 다시 저장하거나 취소할 수 있다.
    pub fn finish_dictation(&self, id: &str, save: bool) -> Result<Option<RecordingInfo>, String> {
        let result = self.finish_input(capture::Origin::Keyboard, id, save);
        self.keyboard
            .finished(id, &result, || self.dictation_status());
        result
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// 이번 단축키 녹음만 받아쓰고 시작할 때의 입력칸에 한 번 넣는다.
    ///
    /// # Errors
    /// 끝낸 녹음이 다르거나 이미 처리했거나 받아쓰기나 보관함 읽기가 실패하면 오류를 돌려준다.
    pub fn transcribe_dictation(
        &self,
        id: &str,
        cleaning: impl FnOnce(),
    ) -> Result<
        (
            seamone_core::dictation::Transcript,
            seamone_core::insert::Delivery,
        ),
        String,
    > {
        self.keyboard.transcribe(self, id, cleaning)
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// # Errors
    /// 보관함의 설정을 읽거나 해석하지 못하면 오류를 돌려준다.
    pub fn dictation_options(&self) -> Result<seamone_core::dictation::Options, String> {
        self.store()?.setting("dictation_options")?.map_or_else(
            || Ok(seamone_core::dictation::Options::default()),
            |value| serde_json::from_str(&value).map_err(|error| error.to_string()),
        )
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    /// # Errors
    /// 받아쓰기 설정을 보관함에 저장하지 못하면 오류를 돌려준다.
    pub fn set_dictation_options(
        &self,
        options: seamone_core::dictation::Options,
    ) -> Result<(), String> {
        let value = serde_json::to_string(&options).map_err(|error| error.to_string())?;
        let store = self.store()?;
        store.set_setting("dictation_options", &value)?;
        if !options.collect_edits {
            self.keyboard.stop_observing();
        }
        Ok(())
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    fn finish_input(
        &self,
        origin: capture::Origin,
        id: &str,
        save: bool,
    ) -> Result<Option<RecordingInfo>, String> {
        let _foreground = self.background.foreground.enter();
        self.recorder.finish(origin, id, save, |audio, active| {
            let library = self.store()?.audio.clone();
            Store::publish_recording(
                &library,
                "마이크 녹음.wav".into(),
                match origin {
                    capture::Origin::Library => seamone_core::review::RecordingKind::Recording,
                    capture::Origin::Keyboard => seamone_core::review::RecordingKind::Dictation,
                },
                audio,
                active,
                || self.store(),
            )
        })
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[must_use]
    pub fn request_close(&self) -> bool {
        self.recorder.request_close()
    }
    pub fn close(&self) {
        self.background.shutdown();
        self.sender.close();
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.receiver.stop();
        self.listening.close();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let Some(preview) = &self.mobile_preview {
            preview.close();
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.keyboard.stop_observing();
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.recorder.close();
    }
}

#[cfg(test)]
mod service_tests;
