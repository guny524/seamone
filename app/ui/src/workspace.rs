use crate::{api, model::ModelSetup, quick_review::QuickReview, setup::Setup};
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    error_marks::ErrorMark,
    ipc::{
        ControlPlaybackArgs, CopyDictationTextArgs, DictationText, EmptyArgs, RecordingArgs,
        RecordingPageArgs, SaveReview, SegmentPlaybackArgs, command,
    },
    playback::{Action as PlaybackAction, Status},
    review::{
        Action, LibraryPage, PlaybackReply, RecordingInfo, Request, Segment, Verdict, validate_text,
    },
    review_flow::{Frame, ReviewFlow, ReviewMode, Ticket},
};
use std::collections::HashMap;

const AWAITING_TRANSCRIPTION: &str = "아직 받아쓰지 않음";

#[derive(Clone, Debug)]
pub struct Playback {
    pub ticket: Ticket,
    pub session: String,
    pub wav: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TranscriptionState {
    Idle,
    Running,
    Failed,
}

#[derive(Clone, PartialEq, Eq)]
pub enum LibraryState {
    Loading,
    Ready,
    Failed(String),
}

enum TextExport {
    Copied,
    FileSaved(bool),
}

enum ReviewEffect {
    Judge,
    Confirm,
    Dismiss,
    Recheck,
    Stay,
}

struct ReviewSave {
    ticket: Ticket,
    effect: ReviewEffect,
    recording_id: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReviewSaveState {
    Saving,
    Failed,
}

#[derive(Clone)]
enum ReviewPreparation {
    Idle,
    Requesting,
    Starting(String),
    Stopping,
}

impl ReviewPreparation {
    fn pending(&self) -> bool {
        !matches!(self, Self::Idle)
    }
}

#[derive(Clone, Copy)]
pub struct Workspace {
    pub library: RwSignal<Option<LibraryPage>>,
    pub can_edit_review: RwSignal<Option<bool>>,
    pub library_state: RwSignal<LibraryState>,
    library_request: RwSignal<u64>,
    pub saved_recording: RwSignal<Option<RecordingInfo>>,
    recording: RwSignal<Option<RecordingInfo>>,
    pub segments: RwSignal<Vec<Segment>>,
    pub marks: RwSignal<Vec<ErrorMark>>,
    pub quick: QuickReview,
    pub preview: StoredValue<QuickReview>,
    pub labeling: RwSignal<bool>,
    pub flow: RwSignal<ReviewFlow>,
    pub draft: RwSignal<String>,
    pub playback: RwSignal<Option<Playback>>,
    preparing_review: RwSignal<ReviewPreparation>,
    stop_starting: Callback<String>,
    pub proof: RwSignal<Option<String>>,
    pub busy: RwSignal<bool>,
    pub transcription: RwSignal<TranscriptionState>,
    pub review_loaded: RwSignal<bool>,
    review_saves: RwSignal<HashMap<String, ReviewSaveState>>,
    completed_before_refresh: RwSignal<HashMap<String, u64>>,
    pub error: RwSignal<String>,
    pub status: RwSignal<String>,
    pub show_info: RwSignal<bool>,
    info_dismissed: RwSignal<bool>,
    navigation: RwSignal<u64>,
    pub model: ModelSetup,
    pub setup: Setup,
}

async fn load_segments(recording: &str) -> Result<Vec<Segment>, String> {
    let mut offset = 0;
    let mut segments = Vec::new();
    loop {
        let page = api::call_typed::<command::GetSegments>(RecordingPageArgs {
            recording_id: recording.to_owned(),
            offset,
        })
        .await?;
        segments.extend(page.segments);
        let Some(next) = page.next_offset else {
            return Ok(segments);
        };
        if next <= offset || next > 10_000 {
            return Err("목록 위치가 잘못됐습니다.".into());
        }
        offset = next;
    }
}

impl Workspace {
    pub fn new() -> Self {
        let error = RwSignal::new(String::new());
        let status = RwSignal::new(String::new());
        Self {
            library: RwSignal::new(None),
            can_edit_review: RwSignal::new(None),
            library_state: RwSignal::new(LibraryState::Loading),
            library_request: RwSignal::new(0),
            saved_recording: RwSignal::new(None),
            recording: RwSignal::new(None),
            segments: RwSignal::new(Vec::new()),
            marks: RwSignal::new(Vec::new()),
            quick: QuickReview::new(error, status),
            preview: StoredValue::new(QuickReview::for_dictation(error, status)),
            labeling: RwSignal::new(false),
            flow: RwSignal::new(ReviewFlow::default()),
            draft: RwSignal::new(String::new()),
            playback: RwSignal::new(None),
            preparing_review: RwSignal::new(ReviewPreparation::Idle),
            stop_starting: Callback::new(Self::stop_session),
            proof: RwSignal::new(None),
            busy: RwSignal::new(false),
            transcription: RwSignal::new(TranscriptionState::Idle),
            review_loaded: RwSignal::new(false),
            review_saves: RwSignal::new(HashMap::new()),
            completed_before_refresh: RwSignal::new(HashMap::new()),
            error,
            status,
            show_info: RwSignal::new(false),
            info_dismissed: RwSignal::new(false),
            navigation: RwSignal::new(0),
            model: ModelSetup::new(),
            setup: Setup::new(),
        }
    }

    /// A desktop workspace whose host has said that this device edits reviews.
    #[cfg(test)]
    pub fn editing() -> Self {
        let workspace = Self::new();
        workspace.can_edit_review.set(Some(true));
        workspace
    }

    pub fn load_review_access(self) {
        spawn_local(async move {
            match api::call_typed::<command::CanEditReview>(EmptyArgs {}).await {
                Ok(can_edit) => self.can_edit_review.set(Some(can_edit)),
                Err(error) => self.error.set(error),
            }
        });
    }

    pub fn refresh(self) {
        self.library_request.update(|n| *n = n.wrapping_add(1));
        let request = self.library_request.get_untracked();
        self.library_state.set(LibraryState::Loading);
        spawn_local(async move {
            let result = api::call_typed::<command::GetLibrary>(EmptyArgs {}).await;
            self.receive_library(request, result);
        });
    }

    pub fn watch_dictation(self, microphone: crate::capture::Microphone, can_open: Signal<bool>) {
        let focus = window_event_listener(leptos::ev::focus, move |_| {
            if matches!(microphone.supported.get_untracked(), Some(Ok(true)))
                && can_open.get_untracked()
                && untrack(|| self.can_reload_transcript())
                && self.library.with_untracked(|page| {
                    page.as_ref().is_some_and(|page| {
                        page.summaries
                            .values()
                            .any(|item| item.kind == seamone_core::review::RecordingKind::Dictation)
                    })
                })
            {
                self.refresh();
            }
        });
        on_cleanup(move || focus.remove());
        let revision = RwSignal::new(0_u64);
        let polling = RwSignal::new(false);
        let pending = RwSignal::new(None::<String>);
        let poll = move || {
            if !matches!(microphone.supported.get_untracked(), Some(Ok(true)))
                || polling.get_untracked()
            {
                return;
            }
            polling.set(true);
            spawn_local(async move {
                let reply = api::call_typed::<command::GetDictation>(EmptyArgs {}).await;
                polling.set(false);
                if let Some(change) = reply.ok().and_then(|reply| reply.library)
                    && change.revision > revision.get_untracked()
                {
                    revision.set(change.revision);
                    self.refresh();
                    if change.open.is_some() {
                        pending.set(change.open);
                    }
                }
            });
        };
        if let Ok(timer) = set_interval_with_handle(poll, std::time::Duration::from_millis(750)) {
            on_cleanup(move || timer.clear());
        }
        Effect::new(move |_| {
            let Some(id) = pending.get() else { return };
            if !can_open.get()
                || !self.can_reload_transcript()
                || self.saving_review(&id)
                || !matches!(self.library_state.get(), LibraryState::Ready)
            {
                return;
            }
            let item = self.library.with(|page| {
                page.as_ref()?
                    .recordings
                    .iter()
                    .find(|info| info.id == id)
                    .cloned()
            });
            pending.set(None);
            if let Some(info) = item {
                self.open(info);
            } else {
                self.error
                    .set("저장한 받아쓰기를 보관함에서 찾지 못했습니다.".into());
            }
        });
    }

    fn receive_library(self, request: u64, result: Result<LibraryPage, String>) {
        if self.library_request.get_untracked() != request {
            return;
        }
        match result {
            Ok(page) => {
                if !page.info_seen && !self.info_dismissed.get_untracked() {
                    self.show_info.set(true);
                }
                for target in [self.recording, self.saved_recording] {
                    let updated = target.with_untracked(|old| {
                        let previous = old.as_ref()?;
                        page.recordings
                            .iter()
                            .find(|info| info.id == previous.id && *info != previous)
                            .cloned()
                    });
                    if let Some(info) = updated {
                        target.set(Some(info));
                    }
                }
                self.completed_before_refresh.update(|completed| {
                    for info in &page.recordings {
                        if info.engine != AWAITING_TRANSCRIPTION {
                            completed.remove(&info.id);
                        }
                    }
                });
                self.library.set(Some(page));
                self.library_state.set(LibraryState::Ready);
            }
            Err(error) => self.library_state.set(LibraryState::Failed(error)),
        }
    }

    pub fn dismiss_info(self) {
        self.info_dismissed.set(true);
        self.show_info.set(false);
        spawn_local(async move {
            if let Err(error) = api::call_typed::<command::DismissInfo>(EmptyArgs {}).await {
                self.error.set(error);
            }
        });
    }

    pub fn needs_intro(self) -> bool {
        !self.info_dismissed.get()
            && self
                .library
                .with(|page| page.as_ref().is_some_and(|page| !page.info_seen))
    }

    pub fn inference_available(self) -> bool {
        self.library
            .with(|page| page.as_ref().is_some_and(|page| page.inference_available))
    }

    pub fn selected_recording(self) -> Option<RecordingInfo> {
        self.recording.get()
    }

    pub fn is_selected(self, id: &str) -> bool {
        self.recording
            .with(|selection| selection.as_ref().is_some_and(|info| info.id == id))
    }

    pub fn completed_before_refresh(self, info: &RecordingInfo) -> bool {
        self.completed_before_refresh
            .with(|completed| completed.get(&info.id) == Some(&info.revision))
    }

    pub fn dictation_summary(self) -> Option<seamone_core::review::RecordingSummary> {
        let selected = self.selected_recording()?;
        if !self.review_loaded.get() || self.segments.with(Vec::is_empty) {
            return None;
        }
        self.library.with(|page| {
            page.as_ref()?
                .summaries
                .get(&selected.id)
                .filter(|summary| {
                    summary.kind == seamone_core::review::RecordingKind::Dictation
                        && summary.preview.is_some()
                })
                .cloned()
        })
    }

    pub fn has_transcription(self) -> bool {
        self.segments.with(|segments| !segments.is_empty())
            || self.selected_recording().is_some_and(|info| {
                info.engine != AWAITING_TRANSCRIPTION || self.completed_before_refresh(&info)
            })
    }

    pub fn can_transcribe(self) -> bool {
        !self.busy.get()
            && self.inference_available()
            && self.model.ready()
            && self.review_loaded.get()
            && self.selected_recording().is_some()
            && !self.has_transcription()
    }

    pub fn can_use_transcript(self) -> bool {
        self.can_reload_transcript()
            && self.review_loaded.get()
            && !self.segments.with(Vec::is_empty)
    }

    pub fn review_save_state(self, id: &str) -> Option<ReviewSaveState> {
        self.review_saves.with(|saves| saves.get(id).copied())
    }

    pub fn saving_review(self, id: &str) -> bool {
        self.review_save_state(id) == Some(ReviewSaveState::Saving)
    }

    pub fn saving_selected_review(self) -> bool {
        self.recording.with(|selection| {
            selection
                .as_ref()
                .is_some_and(|info| self.saving_review(&info.id))
        })
    }

    pub fn can_reload_transcript(self) -> bool {
        !self.busy.get() && !self.saving_selected_review()
    }

    fn advance_navigation(self) {
        self.navigation.update(|n| *n = n.wrapping_add(1));
    }

    fn begin_operation(self) -> u64 {
        self.advance_navigation();
        self.busy.set(true);
        self.error.set(String::new());
        self.navigation.get_untracked()
    }

    pub fn open(self, info: RecordingInfo) {
        if self.busy.get_untracked() || untrack(|| self.saving_review(&info.id)) {
            return;
        }
        self.exit();
        if !untrack(|| self.is_selected(&info.id)) {
            self.transcription.set(TranscriptionState::Idle);
            self.segments.set(Vec::new());
            self.marks.set(Vec::new());
        }
        self.status.set(String::new());
        let navigation = self.begin_operation();
        let id = info.id.clone();
        self.recording.set(Some(info));
        self.load_review_data(id, navigation);
    }

    pub fn can_close(self) -> bool {
        !self.busy.get() && self.selected_recording().is_some() && !self.saving_selected_review()
    }

    /// Returns to the library list; pending replies for the closed recording are ignored.
    pub fn close(self) {
        if !untrack(|| self.can_close()) {
            return;
        }
        self.exit();
        self.advance_navigation();
        self.recording.set(None);
        self.segments.set(Vec::new());
        self.marks.set(Vec::new());
        self.transcription.set(TranscriptionState::Idle);
        self.review_loaded.set(false);
        self.status.set(String::new());
        self.error.set(String::new());
    }

    fn load_review_data(self, id: String, navigation: u64) {
        self.review_loaded.set(false);
        spawn_local(async move {
            let result =
                async { Ok::<_, String>((load_segments(&id).await?, load_marks(&id).await?)) }
                    .await;
            self.receive_review_data(navigation, result);
        });
    }

    fn receive_review_data(
        self,
        navigation: u64,
        result: Result<(Vec<Segment>, Vec<ErrorMark>), String>,
    ) {
        if self.navigation.get_untracked() != navigation {
            return;
        }
        match result {
            Ok((segments, marks)) => {
                self.segments.set(segments);
                self.marks.set(marks);
                if let Some(info) = self.recording.get_untracked() {
                    self.review_saves.update(|saves| {
                        if saves.get(&info.id) == Some(&ReviewSaveState::Failed) {
                            saves.remove(&info.id);
                        }
                    });
                }
                self.review_loaded.set(true);
                if untrack(|| self.has_transcription()) {
                    self.transcription.set(TranscriptionState::Idle);
                }
            }
            Err(e) => self.error.set(e),
        }
        self.busy.set(false);
    }

    pub fn refresh_quick_results(self) {
        let Some(info) = self.recording.get_untracked() else {
            return;
        };
        let navigation = self.begin_operation();
        self.load_review_data(info.id, navigation);
    }

    pub fn can_open_quick_correction(self) -> bool {
        self.can_use_transcript()
            && self.quick.recording.with(Option::is_some)
            && !self.quick.saving.get()
            && self.quick.narrowing.with(Option::is_none)
    }

    pub fn open_quick_correction(self) {
        if !untrack(|| self.can_open_quick_correction()) {
            return;
        }
        self.quick.exit();
        self.status.set(String::new());
        self.start(ReviewMode::Correction, &self.segments.get_untracked());
    }

    pub fn import(self) {
        if self.busy.get_untracked() {
            return;
        }
        self.begin_operation();
        self.status.set(String::new());
        spawn_local(async move {
            let result = api::call_typed::<command::ImportAudio>(EmptyArgs {}).await;
            self.busy.set(false);
            match result {
                Ok(Some(info)) => {
                    self.open_ingested(info);
                }
                Ok(None) => {}
                Err(e) => self.error.set(e),
            }
        });
    }

    fn can_open_ingested(self) -> bool {
        let editing = self
            .flow
            .with_untracked(|flow| flow.frame().is_some() || flow.mode() != ReviewMode::Browse);
        !self.busy.get_untracked()
            && !editing
            && self.quick.recording.with_untracked(Option::is_none)
    }

    pub fn after_microphone_save(self) -> impl FnOnce(RecordingInfo) {
        let target = self
            .can_open_ingested()
            .then(|| self.navigation.get_untracked());
        move |info| {
            if target == Some(self.navigation.get_untracked()) {
                self.open_ingested(info);
            } else {
                self.remember_saved(info);
            }
        }
    }

    pub fn open_ingested(self, info: RecordingInfo) {
        self.remember_saved(info.clone());
        if self.can_open_ingested() {
            self.open(info);
        }
    }

    fn remember_saved(self, info: RecordingInfo) {
        self.library.update(|page| {
            if let Some(page) = page {
                page.recordings.retain(|r| r.id != info.id);
                page.recordings.insert(0, info.clone());
            }
        });
        self.saved_recording.set(Some(info));
        self.refresh();
    }

    pub fn transcribe(self) {
        if !untrack(|| self.can_transcribe()) {
            return;
        }
        let Some(info) = untrack(|| self.selected_recording()) else {
            return;
        };
        let navigation = self.begin_operation();
        self.transcription.set(TranscriptionState::Running);
        self.status
            .set("기기 안에서 받아쓰는 중입니다. 녹음 길이에 따라 시간이 걸릴 수 있습니다.".into());
        spawn_local(async move {
            let result = api::call_typed::<command::TranscribeRecording>(RecordingArgs {
                recording_id: info.id.clone(),
            })
            .await;
            self.receive_transcription(navigation, info, result);
        });
    }

    fn receive_transcription(
        self,
        navigation: u64,
        info: RecordingInfo,
        result: Result<Vec<Segment>, String>,
    ) {
        if self.navigation.get_untracked() != navigation {
            return;
        }
        match result {
            Ok(segments) => {
                self.completed_before_refresh.update(|completed| {
                    completed.insert(info.id, info.revision);
                });
                self.transcription.set(TranscriptionState::Idle);
                self.status.set(if segments.is_empty() {
                    "받아쓰기를 마쳤습니다. 인식된 조각은 0개입니다.".into()
                } else {
                    format!(
                        "받아쓰기를 마쳤습니다. {}개 조각을 이 기기에 저장했습니다.",
                        segments.len()
                    )
                });
                self.segments.set(segments);
                self.refresh();
            }
            Err(error) => {
                self.transcription.set(TranscriptionState::Failed);
                self.error.set(error);
                self.status.set(
                    "오류 안내를 확인하세요. 모델 문제라면 앱을 다시 열어 모델을 확인한 뒤 같은 녹음에서 다시 받아쓰세요.".into(),
                );
            }
        }
        self.busy.set(false);
    }

    pub fn start(self, mode: ReviewMode, segments: &[Segment]) {
        if self.can_edit_review.get_untracked() != Some(true)
            || !untrack(|| self.can_use_transcript())
        {
            return;
        }
        self.advance_navigation();
        self.flow.update(|flow| flow.start(mode, segments));
        self.load_current_draft();
    }

    fn load_current_draft(self) {
        self.clear_review_playback();
        self.sync_draft();
    }

    fn clear_review_playback(self) {
        if let ReviewPreparation::Starting(session) = self.preparing_review.get_untracked() {
            self.preparing_review.set(ReviewPreparation::Stopping);
            self.stop_starting.run(session);
        }
        self.playback.set(None);
        self.proof.set(None);
        self.error.set(String::new());
    }

    pub fn can_select_correction(self) -> bool {
        self.can_use_transcript()
            && self.flow.with(ReviewFlow::can_select_correction)
            && !self.draft_changed()
    }

    pub fn select_correction(self, target: &Frame) {
        if !untrack(|| self.can_select_correction()) {
            return;
        }
        let mut changed = false;
        self.flow
            .update(|flow| changed = flow.select_correction(target));
        if changed {
            self.load_current_draft();
            self.status.set(String::new());
        }
    }

    /// Moves past the current piece unless its draft has unsaved changes, which the move would drop.
    pub fn skip(self) {
        if self.draft_changed() {
            return;
        }
        let mut skipped = false;
        self.flow.update(|f| skipped = f.skip());
        if skipped {
            self.load_current_draft();
            self.status
                .set("이 조각은 판정하지 않고 남겼습니다.".into());
        }
    }

    pub fn exit(self) {
        self.labeling.set(false);
        self.preview.get_value().exit();
        self.flow.update(ReviewFlow::exit);
        self.clear_review_playback();
    }

    /// A desktop reviews a finished transcript. A phone only listens, with or without one.
    pub fn quick_recording(self) -> Option<RecordingInfo> {
        let ready = match self.can_edit_review.get() {
            Some(true) => self.can_use_transcript(),
            Some(false) => self.can_reload_transcript(),
            None => false,
        };
        if !ready || self.preparing_review.with(ReviewPreparation::pending) {
            return None;
        }
        self.selected_recording()
    }

    pub fn start_quick(self) {
        if let Some(recording) = untrack(|| self.quick_recording()) {
            self.advance_navigation();
            self.exit();
            self.quick.start(recording);
        }
    }

    pub fn confirm_quick(self) {
        if self.can_edit_review.get_untracked() != Some(true) {
            return;
        }
        self.quick
            .confirm(Callback::new(move |()| self.refresh_quick_results()));
    }

    pub fn leave_quick(self) {
        if self.quick.saving.get_untracked() {
            return;
        }
        self.quick.exit();
        if let Some(info) = self.recording.get_untracked() {
            self.open(info);
            self.refresh();
        }
    }

    pub fn current(self) -> Option<Segment> {
        let frame = self.flow.with(|flow| flow.frame().cloned())?;
        self.segments.with(|segments| {
            segments
                .iter()
                .find(|s| s.id == frame.id && s.revision == frame.revision)
                .cloned()
        })
    }

    pub fn draft_valid(self) -> bool {
        self.draft.with(|text| validate_text(text).is_ok())
    }

    pub fn draft_changed(self) -> bool {
        self.current()
            .is_some_and(|s| self.draft.with(|text| *text != s.text))
    }

    pub fn can_save_draft(self) -> bool {
        !self.flow.with(ReviewFlow::busy) && self.draft_valid() && self.draft_changed()
    }

    pub fn can_accept_original(self) -> bool {
        self.flow.with(ReviewFlow::listened)
            && self
                .current()
                .is_some_and(|s| validate_text(&s.text).is_ok())
    }

    pub fn can_confirm_draft(self) -> bool {
        self.flow.with(ReviewFlow::listened)
            && self
                .current()
                .is_some_and(|s| self.draft.with(|text| s.can_confirm_correction(text)))
    }

    fn sync_draft(self) {
        self.draft
            .set(self.current().map_or_else(String::new, |s| s.text));
    }

    pub fn preparation_pending(self) -> bool {
        self.preparing_review.with(ReviewPreparation::pending)
            || self.quick.preparation_pending()
            || self.preview.get_value().preparation_pending()
    }

    pub fn stop_label_playback(self) {
        self.preview.get_value().exit();
        if let Some(playback) = self.playback.get_untracked() {
            self.flow.update(|flow| {
                flow.playback_failed(&playback.ticket);
            });
            self.clear_review_playback();
        }
    }

    fn begin_playback(self) -> Option<Ticket> {
        if untrack(|| self.preparation_pending()) {
            return None;
        }
        let ticket = self.flow.try_update(ReviewFlow::play)??;
        self.preparing_review.set(ReviewPreparation::Requesting);
        self.clear_review_playback();
        Some(ticket)
    }

    pub fn play(self) {
        let Some(ticket) = self.begin_playback() else {
            return;
        };
        spawn_local(async move {
            let result = api::call_typed::<command::GetPlayback>(SegmentPlaybackArgs {
                segment_id: ticket.frame.id.clone(),
                revision: ticket.frame.revision,
            })
            .await;
            self.receive_playback(ticket, result, api::call_typed::<command::ControlPlayback>)
                .await;
        });
    }

    async fn receive_playback(
        self,
        ticket: Ticket,
        result: Result<PlaybackReply, String>,
        control: impl AsyncFnMut(ControlPlaybackArgs) -> Result<Status, String>,
    ) {
        match result {
            Ok(reply) => self.play_prepared(ticket, reply, control).await,
            Err(error) => self.playback_error(&ticket, error),
        }
        self.preparing_review.set(ReviewPreparation::Idle);
    }

    async fn play_prepared(
        self,
        ticket: Ticket,
        reply: PlaybackReply,
        mut control: impl AsyncFnMut(ControlPlaybackArgs) -> Result<Status, String>,
    ) {
        if self.flow.with_untracked(|flow| flow.loading(&ticket)) {
            self.preparing_review
                .set(ReviewPreparation::Starting(reply.session.clone()));
            let played = control(ControlPlaybackArgs {
                session: reply.session.clone(),
                action: PlaybackAction::Play,
            })
            .await;
            if played.is_ok() && self.flow.try_update(|flow| flow.loaded(&ticket)) == Some(true) {
                self.playback.set(Some(Playback {
                    ticket,
                    session: reply.session,
                    wav: reply.wav_base64,
                }));
                return;
            }
            if let Err(error) = played {
                self.playback_error(&ticket, error);
            }
        }
        self.preparing_review.set(ReviewPreparation::Stopping);
        let _ = control(ControlPlaybackArgs {
            session: reply.session,
            action: PlaybackAction::Stop,
        })
        .await;
    }

    pub async fn control_playback(
        playback: &Playback,
        action: PlaybackAction,
    ) -> Result<Status, String> {
        api::call_typed::<command::ControlPlayback>(ControlPlaybackArgs {
            session: playback.session.clone(),
            action,
        })
        .await
    }

    pub fn observe_playback(self, playback: &Playback, status: &Status) -> bool {
        if !self.playback.with_untracked(|current| {
            current.as_ref().is_some_and(|current| {
                current.session == playback.session && current.ticket == playback.ticket
            })
        }) {
            return false;
        }
        if status.session.as_deref() != Some(playback.session.as_str())
            || status.state == seamone_core::playback::State::Failed
        {
            self.playback_error(
                &playback.ticket,
                status
                    .error
                    .clone()
                    .unwrap_or_else(|| "재생이 바뀌었습니다. 현재 조각을 다시 여세요.".into()),
            );
            return false;
        }
        if status.heard && !self.flow.with_untracked(ReviewFlow::listened) {
            let mut active = false;
            self.flow
                .update(|flow| active = flow.ended(&playback.ticket));
            if active {
                self.proof.set(Some(playback.session.clone()));
            }
        }
        true
    }

    pub fn stop_session(session: String) {
        api::stop_playback(session);
    }

    pub fn playback_error(self, ticket: &Ticket, message: String) {
        let mut active = false;
        self.flow
            .update(|flow| active = flow.playback_failed(ticket));
        if active {
            self.error.set(message);
            self.playback.set(None);
            self.proof.set(None);
        }
    }

    fn begin_review_save(self, action: &Action) -> Option<ReviewSave> {
        if self.can_edit_review.get_untracked() != Some(true) {
            return None;
        }
        let segment = untrack(|| self.current())?;
        if untrack(|| self.saving_review(&segment.recording_id)) {
            return None;
        }
        match action {
            Action::SaveDraft { text } if *text == segment.text || validate_text(text).is_err() => {
                return None;
            }
            Action::Judge {
                verdict: Verdict::Yes,
            } if validate_text(&segment.text).is_err() => return None,
            Action::CorrectAndConfirm { text } if !segment.can_confirm_correction(text) => {
                return None;
            }
            Action::ConfirmCorrection
                if segment.text != self.draft.get_untracked()
                    || !segment.can_confirm_correction(&segment.text) =>
            {
                return None;
            }
            _ => {}
        }
        let effect = match action {
            Action::Judge { .. } => ReviewEffect::Judge,
            Action::CorrectAndConfirm { .. } | Action::ConfirmCorrection => ReviewEffect::Confirm,
            Action::DismissErrorMark => ReviewEffect::Dismiss,
            Action::Invalidate if segment.rejected_text_unchanged(&segment.text) => {
                ReviewEffect::Recheck
            }
            Action::SaveDraft { .. } | Action::Invalidate => ReviewEffect::Stay,
        };
        let ticket = self
            .flow
            .try_update(|flow| flow.submit(action.required_evidence().requires_playback()))??;
        self.review_saves.update(|saves| {
            saves.insert(segment.recording_id.clone(), ReviewSaveState::Saving);
        });
        self.error.set(String::new());
        self.status.set(String::new());
        self.playback.set(None);
        Some(ReviewSave {
            ticket,
            effect,
            recording_id: segment.recording_id,
        })
    }

    pub fn save(self, action: Action) {
        let Some(write) = self.begin_review_save(&action) else {
            return;
        };
        let proof = self.proof.get_untracked();
        spawn_local(async move {
            let request = Request {
                event_id: api::event_id(),
                segment_id: write.ticket.frame.id.clone(),
                expected_revision: write.ticket.frame.revision,
                action,
            };
            let result =
                api::call_typed::<command::SaveReview>(SaveReview { request, proof }).await;
            self.receive_review_save(write, result);
        });
    }

    fn receive_review_save(self, write: ReviewSave, result: Result<Segment, String>) {
        let ReviewSave {
            ticket,
            effect,
            recording_id,
        } = write;
        self.review_saves.update(|saves| {
            if result.is_err() {
                saves.insert(recording_id.clone(), ReviewSaveState::Failed);
            } else {
                saves.remove(&recording_id);
            }
        });
        let selected = untrack(|| self.is_selected(&recording_id));
        match result {
            Ok(saved) => {
                let mut active = false;
                self.flow.update(|flow| {
                    let advance = matches!(effect, ReviewEffect::Judge | ReviewEffect::Confirm)
                        || (matches!(effect, ReviewEffect::Dismiss)
                            && flow.mode() == ReviewMode::Correction
                            && !saved.needs_review());
                    active = flow.saved(&ticket, &saved, advance);
                });
                if selected {
                    self.segments.update(|segments| {
                        if let Some(segment) = segments.iter_mut().find(|s| {
                            s.recording_id == saved.recording_id
                                && s.recording_revision == saved.recording_revision
                                && s.id == saved.id
                                && s.revision <= saved.revision
                        }) {
                            *segment = saved.clone();
                        }
                    });
                }
                self.refresh();
                if active {
                    self.proof.set(None);
                    self.sync_draft();
                    if matches!(effect, ReviewEffect::Recheck) && !saved.needs_review() {
                        self.start(ReviewMode::Binary, std::slice::from_ref(&saved));
                    }
                    self.status.set(
                        match effect {
                            ReviewEffect::Dismiss => "이 조각의 오류 판정을 해제했습니다.",
                            ReviewEffect::Confirm => "교정을 확정했습니다.",
                            _ => "기기에 저장했습니다.",
                        }
                        .into(),
                    );
                }
            }
            Err(e) => {
                let mut active = false;
                self.flow.update(|flow| active = flow.save_failed(&ticket));
                if active {
                    self.error.set(e);
                    self.proof.set(None);
                } else if selected && self.error.with_untracked(String::is_empty) {
                    self.error
                        .set(format!("검수 내용을 저장하지 못했습니다. {e}"));
                }
            }
        }
    }

    pub fn copy_record(self, recording_id: String, part: Option<DictationText>) {
        if self.busy.get_untracked() {
            return;
        }
        let navigation = self.begin_operation();
        self.status.set(String::new());
        spawn_local(async move {
            let result = match part {
                Some(part) => {
                    api::call_typed::<command::CopyDictationText>(CopyDictationTextArgs {
                        recording_id,
                        part,
                    })
                    .await
                }
                None => {
                    api::call_typed::<command::CopySavedText>(RecordingArgs { recording_id }).await
                }
            };
            self.receive_export(navigation, result.map(|()| TextExport::Copied));
        });
    }

    pub fn export(self, copy: bool) {
        if !untrack(|| self.can_use_transcript()) {
            return;
        }
        let Some(info) = self.recording.get_untracked() else {
            return;
        };
        if copy {
            self.copy_record(info.id, None);
            return;
        }
        let navigation = self.begin_operation();
        self.status.set(String::new());
        spawn_local(async move {
            let args = RecordingArgs {
                recording_id: info.id,
            };
            let result = api::call_typed::<command::SaveTextFile>(args)
                .await
                .map(TextExport::FileSaved);
            self.receive_export(navigation, result);
        });
    }

    fn receive_export(self, navigation: u64, result: Result<TextExport, String>) {
        if self.navigation.get_untracked() != navigation {
            return;
        }
        self.busy.set(false);
        let message = match result {
            Ok(TextExport::Copied) => "저장한 글을 복사했습니다.",
            Ok(TextExport::FileSaved(true)) => "텍스트 파일을 저장했습니다.",
            Ok(TextExport::FileSaved(false)) => "텍스트 파일 저장을 취소했습니다.",
            Err(error) => {
                self.error.set(error);
                return;
            }
        };
        self.status.set(message.into());
    }
}

async fn load_marks(recording: &str) -> Result<Vec<ErrorMark>, String> {
    let mut offset = 0;
    let mut marks = Vec::new();
    loop {
        let page = api::call_typed::<command::GetErrorMarks>(RecordingPageArgs {
            recording_id: recording.to_owned(),
            offset,
        })
        .await?;
        marks.extend(page.marks);
        let Some(next) = page.next_offset else {
            return Ok(marks);
        };
        if next <= offset {
            return Err("오류 구간 목록 위치가 잘못됐습니다.".into());
        }
        offset = next;
    }
}

#[cfg(test)]
mod first_transcription_tests;

#[cfg(test)]
fn finish_playback(workspace: &Workspace) {
    workspace.flow.update(|flow| {
        let ticket = flow.play().unwrap();
        assert!(flow.loaded(&ticket));
        assert!(flow.ended(&ticket));
    });
    workspace.proof.set(Some("proof".into()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use seamone_core::review::MAX_TEXT_BYTES;
    use serde_json::json;

    #[test]
    fn blank_transcript_cannot_be_accepted_after_playback() {
        Owner::new().with(|| {
            let workspace = Workspace::editing();
            let segment: Segment = serde_json::from_value(json!({
                "id":"s","recording_id":"r","recording_revision":1,"revision":1,
                "range":{"start":0,"end":16000},"machine_text":" ","text":" ",
                "verdict":null,"needs_correction":false,"verified":null
            }))
            .unwrap();
            workspace.segments.set(vec![segment.clone()]);
            workspace.review_loaded.set(true);
            workspace.start(ReviewMode::Binary, &[segment]);
            finish_playback(&workspace);
            assert!(!workspace.can_accept_original());
            workspace.save(Action::Judge {
                verdict: Verdict::Yes,
            });
            assert!(workspace.flow.with(ReviewFlow::listened));
            assert_eq!(workspace.proof.get().as_deref(), Some("proof"));
        });
    }

    #[test]
    fn invalid_drafts_never_submit_or_consume_playback() {
        Owner::new().with(|| {
            let workspace = Workspace::editing();
            let segment: Segment = serde_json::from_value(json!({
                "id":"s","recording_id":"r","recording_revision":1,"revision":1,
                "range":{"start":0,"end":16000},"machine_text":"글","text":"글",
                "verdict":"no","needs_correction":true,"verified":null
            }))
            .unwrap();
            workspace.segments.set(vec![segment.clone()]);
            workspace.review_loaded.set(true);
            workspace.start(ReviewMode::Correction, &[segment]);
            let limit = "가".repeat(MAX_TEXT_BYTES / 3) + "ab";
            workspace.draft.set(limit.clone());
            assert!(workspace.draft_valid());
            assert!(workspace.can_save_draft());
            assert!(!workspace.can_confirm_draft());
            finish_playback(&workspace);
            for text in [" \t\n\u{3000}".into(), limit.clone() + "z"] {
                workspace.draft.set(text.clone());
                assert!(!workspace.draft_valid());
                assert!(!workspace.can_save_draft());
                assert!(!workspace.can_confirm_draft());
                workspace.save(Action::SaveDraft { text: text.clone() });
                workspace.save(Action::CorrectAndConfirm { text });
                assert!(workspace.flow.with(ReviewFlow::listened));
                assert_eq!(workspace.proof.get().as_deref(), Some("proof"));
            }
            workspace.draft.set("글".into());
            assert!(!workspace.can_save_draft());
            workspace.save(Action::SaveDraft { text: "글".into() });
            assert!(workspace.flow.with(ReviewFlow::listened));
            assert_eq!(workspace.proof.get().as_deref(), Some("proof"));
            workspace.draft.set(" 글 ".into());
            assert!(workspace.can_save_draft());
            assert!(!workspace.can_confirm_draft());
            workspace.draft.set(limit);
            assert!(workspace.can_confirm_draft());
        });
    }
}
