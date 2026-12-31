use crate::api;
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    capture::Status,
    ipc::{EmptyArgs, FinishRecordingArgs, PauseRecordingArgs, command},
    review::RecordingInfo,
};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    Start,
    Pause,
    Resume,
    Save,
    Cancel,
}

#[derive(Clone, Copy)]
pub(crate) struct Microphone {
    status: RwSignal<Status>,
    pub(crate) supported: RwSignal<Option<Result<bool, String>>>,
    action: RwSignal<Action>,
    version: RwSignal<u32>,
    polling: RwSignal<bool>,
    busy: RwSignal<bool>,
    error: RwSignal<String>,
    notice: RwSignal<String>,
}

impl Microphone {
    #[cfg(test)]
    pub(crate) fn detached(busy: RwSignal<bool>) -> Self {
        Self {
            status: RwSignal::new(Status::Idle),
            supported: RwSignal::new(Some(Ok(true))),
            action: RwSignal::new(Action::None),
            version: RwSignal::new(0),
            polling: RwSignal::new(false),
            busy,
            error: RwSignal::new(String::new()),
            notice: RwSignal::new(String::new()),
        }
    }

    pub(crate) fn new(busy: RwSignal<bool>) -> Self {
        let microphone = Self {
            status: RwSignal::new(Status::Unavailable),
            supported: RwSignal::new(None),
            action: RwSignal::new(Action::None),
            version: RwSignal::new(0),
            polling: RwSignal::new(false),
            busy,
            error: RwSignal::new(String::new()),
            notice: RwSignal::new(String::new()),
        };
        microphone.poll();
        if let Ok(timer) = set_interval_with_handle(
            move || {
                if matches!(
                    microphone.status.get_untracked(),
                    Status::Starting { .. }
                        | Status::Recording { .. }
                        | Status::Paused { .. }
                        | Status::Finishing { .. }
                ) {
                    microphone.poll();
                }
            },
            Duration::from_millis(250),
        ) {
            on_cleanup(move || timer.clear());
        }
        microphone
    }

    pub(crate) fn can_offer_start(self) -> bool {
        matches!(self.status.get(), Status::Idle | Status::Failed { .. })
    }

    /// True while a recording session is open or being opened, saved or cancelled.
    pub(crate) fn capturing(self) -> bool {
        self.action.get() != Action::None
            || !matches!(
                self.status.get(),
                Status::Idle | Status::Unavailable | Status::Failed { .. }
            )
    }

    pub(crate) fn start_disabled(self) -> bool {
        self.busy.get() || self.action.get() != Action::None
    }

    fn poll(self) {
        if self.polling.get_untracked() || self.action.get_untracked() != Action::None {
            return;
        }
        self.polling.set(true);
        let version = self.version.get_untracked();
        spawn_local(async move {
            let result = api::call_typed::<command::GetCaptureStatus>(EmptyArgs {}).await;
            self.polling.set(false);
            if version != self.version.get_untracked() {
                return;
            }
            match result {
                Ok(status) => {
                    if self.supported.get_untracked().is_none() {
                        self.supported
                            .set(Some(Ok(!matches!(status, Status::Unavailable))));
                    }
                    if self.status.with_untracked(|current| *current != status) {
                        self.status.set(status);
                    }
                }
                Err(error) => {
                    if self.supported.get_untracked().is_none() {
                        self.supported.set(Some(Err(error.clone())));
                    }
                    self.error.set(error);
                }
            }
        });
    }

    pub(crate) fn retry_support(self) {
        self.error.set(String::new());
        self.supported.set(None);
        self.poll();
    }

    fn begin(self, action: Action) {
        self.version
            .update(|version| *version = version.wrapping_add(1));
        self.action.set(action);
        self.error.set(String::new());
        self.notice.set(String::new());
    }

    pub(crate) fn start(self) {
        if untrack(|| self.start_disabled() || !self.can_offer_start()) {
            return;
        }
        self.begin(Action::Start);
        spawn_local(async move {
            match api::call_typed::<command::StartRecording>(EmptyArgs {}).await {
                Ok(status) => self.status.set(status),
                Err(error) => self.error.set(error),
            }
            self.action.set(Action::None);
            self.poll();
        });
    }

    fn toggle_pause(self) {
        if self.action.get_untracked() != Action::None {
            return;
        }
        let (session_id, paused) = match self.status.get_untracked() {
            Status::Recording { session_id, .. } => (session_id, true),
            Status::Paused { session_id, .. } => (session_id, false),
            _ => return,
        };
        self.begin(if paused {
            Action::Pause
        } else {
            Action::Resume
        });
        spawn_local(async move {
            match api::call_typed::<command::PauseRecording>(PauseRecordingArgs {
                session_id,
                paused,
            })
            .await
            {
                Ok(status) => self.status.set(status),
                Err(error) => self.error.set(error),
            }
            self.action.set(Action::None);
            self.poll();
        });
    }

    pub(crate) fn save(self, on_saved: impl FnOnce(RecordingInfo) + 'static) {
        self.finish(true, on_saved);
    }

    fn finish(self, save: bool, on_saved: impl FnOnce(RecordingInfo) + 'static) {
        if self.action.get_untracked() != Action::None {
            return;
        }
        let id = match self.status.get_untracked() {
            Status::Starting { session_id } if !save => session_id,
            Status::Recording { session_id, .. }
            | Status::Paused { session_id, .. }
            | Status::LimitReached { session_id }
            | Status::Interrupted { session_id, .. } => session_id,
            _ => return,
        };
        self.begin(if save { Action::Save } else { Action::Cancel });
        spawn_local(async move {
            match api::call_typed::<command::FinishRecording>(FinishRecordingArgs {
                session_id: id,
                save,
            })
            .await
            {
                Ok(Some(info)) => {
                    self.status.set(Status::Idle);
                    on_saved(info);
                }
                Ok(None) => {
                    self.status.set(Status::Idle);
                    self.notice.set("녹음을 취소했습니다.".into());
                }
                Err(error) => self.error.set(error),
            }
            self.action.set(Action::None);
            self.poll();
        });
    }
}

pub(crate) fn elapsed(seconds: u64) -> String {
    let minutes = (seconds / 60) % 60;
    let hours = seconds / 3_600;
    let rest = seconds % 60;
    if hours == 0 {
        format!("{minutes:02}:{rest:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{rest:02}")
    }
}

fn panel_visible(status: &Status, action: Action, has_notice: bool) -> bool {
    match status {
        Status::Unavailable => false,
        Status::Idle => action != Action::None || has_notice,
        _ => true,
    }
}

/// The library's start button; the recording itself is shown by `MicrophonePanel`.
#[component]
pub(crate) fn RecordButton(microphone: Microphone) -> impl IntoView {
    view! {
        <Show when=move || microphone.can_offer_start()>
            <button class="primary record-start" disabled=move || microphone.start_disabled()
                on:click=move |_| microphone.start()>
                <span class="record-dot" aria-hidden="true"></span>"녹음 시작"
            </button>
        </Show>
    }
}

#[component]
pub(crate) fn MicrophonePanel(microphone: Microphone, on_save: Callback<()>) -> impl IntoView {
    let active = move || {
        matches!(
            microphone.status.get(),
            Status::Starting { .. }
                | Status::Recording { .. }
                | Status::Paused { .. }
                | Status::LimitReached { .. }
                | Status::Interrupted { .. }
        )
    };
    let can_save = move || {
        matches!(
            microphone.status.get(),
            Status::Recording { .. }
                | Status::Paused { .. }
                | Status::LimitReached { .. }
                | Status::Interrupted { .. }
        )
    };
    let live = move || matches!(microphone.status.get(), Status::Recording { .. });
    let paused = move || matches!(microphone.status.get(), Status::Paused { .. });
    let can_pause = move || live() || paused();
    view! {
        <Show when=move || panel_visible(&microphone.status.get(), microphone.action.get(), !microphone.notice.with(String::is_empty))>
            <section class="recording-card" class:is-live=live class:is-paused=paused aria-labelledby="microphone-heading">
                <div class="recording-card-head">
                    <h2 id="microphone-heading">"마이크 녹음"</h2>
                    <Show when=live>
                        <span class="badge live"><span class="record-dot" aria-hidden="true"></span>"녹음 중"</span>
                    </Show>
                    <Show when=paused><span class="badge">"일시 정지됨"</span></Show>
                </div>
                <Show when=move || !matches!(microphone.status.get(), Status::LimitReached { .. })>
                    <p class="recording-timer" aria-hidden="true">{move || match microphone.status.get() {
                        Status::Recording { elapsed_seconds, tenth,.. } | Status::Paused {elapsed_seconds,tenth,..} => format!("{}.{tenth}",elapsed(u64::from(elapsed_seconds))),
                        Status::Interrupted { elapsed_seconds, .. } => elapsed(u64::from(elapsed_seconds)),
                        _ => "00:00".into(),
                    }}</p>
                </Show>
                <Show when=can_pause>
                    <meter aria-label="마이크 음량" min="0" max="100" value=move ||match microphone.status.get() {
                        Status::Recording{level,..}=>level, _=>0,
                    }></meter>
                    <p>"일시 정지한 동안에는 녹음되지 않습니다."</p>
                </Show>
                <div class="toolbar">
                    <Show when=can_pause>
                        <button disabled=move ||microphone.action.get()!=Action::None on:click=move |_|microphone.toggle_pause()>
                            {move ||if paused(){"다시 시작"}else{"일시 정지"}}
                        </button>
                    </Show>
                    <Show when=active>
                        <button class="primary" disabled=move || !can_save() || microphone.action.get() != Action::None
                            on:click=move |_| on_save.run(())>"멈추고 저장"</button>
                        <button disabled=move || microphone.action.get() != Action::None
                            on:click=move |_| microphone.finish(false, |_| {})>"녹음 취소"</button>
                    </Show>
                </div>
                <Show when=move || !microphone.notice.with(String::is_empty)>
                    <p class="status" role="status">{move || microphone.notice.get()}</p>
                </Show>
                <p aria-live="polite">{move || match microphone.action.get() {
                    Action::Start => "마이크를 여는 중입니다.".into(),
                    Action::Pause => "일시 정지하는 중입니다.".into(),
                    Action::Resume => "녹음을 다시 시작하는 중입니다.".into(),
                    Action::Save => "녹음을 저장하는 중입니다.".into(),
                    Action::Cancel => "녹음을 취소하는 중입니다.".into(),
                    Action::None => match microphone.status.get() {
                        Status::Starting { .. } => "마이크 입력을 기다리는 중입니다.".into(),
                        Status::Recording { elapsed_seconds, .. } => format!("녹음 중 {}", elapsed(u64::from(elapsed_seconds))),
                        Status::Paused { elapsed_seconds, .. } => format!("일시 정지 중 {}", elapsed(u64::from(elapsed_seconds))),
                        Status::LimitReached { .. } => "WAV 파일의 용량 한도에 도달했습니다. 녹음을 저장하거나 취소한 뒤 창을 닫을 수 있습니다.".into(),
                        Status::Interrupted { elapsed_seconds, reason, .. } => format!(
                            "{reason} 받은 음성 {}. 녹음을 저장하거나 취소한 뒤 창을 닫을 수 있습니다.",
                            elapsed(u64::from(elapsed_seconds)),
                        ),
                        Status::Finishing { .. } => "녹음을 마무리하는 중입니다.".into(),
                        Status::Failed { .. } => String::new(),
                        _ => "기본 마이크로 녹음합니다. 멈추고 저장하면 보관함에 저장하고 바로 엽니다.".into(),
                    }
                }}</p>
                <Show when=move || matches!(microphone.status.get(), Status::Failed { .. })>
                    <p class="error" role="alert">{move || if let Status::Failed { message } = microphone.status.get() { message } else { String::new() }}</p>
                    <p>"마이크 권한과 연결을 확인한 뒤 녹음 시작을 다시 누르세요. 음성 파일 가져오기로 시작할 수도 있습니다."</p>
                </Show>
            </section>
        </Show>
        <Show when=move || !microphone.error.with(String::is_empty)>
            <p class="error" role="alert" aria-label="녹음 오류">{move || microphone.error.get()}</p>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Status, elapsed, panel_visible};

    #[test]
    fn capture_failure_stays_visible_while_reviewing() {
        assert!(!panel_visible(&Status::Unavailable, Action::None, true));
        assert!(!panel_visible(&Status::Idle, Action::None, false));
        assert!(panel_visible(&Status::Idle, Action::Start, false));
        assert!(panel_visible(&Status::Idle, Action::None, true));
        let failed = Status::Failed {
            message: "저장 공간이 부족합니다.".into(),
        };
        assert!(panel_visible(&failed, Action::None, false));
    }

    #[test]
    fn elapsed_shows_hours_when_a_recording_crosses_the_hour() {
        assert_eq!(elapsed(12), "00:12");
        assert_eq!(elapsed(3_599), "59:59");
        assert_eq!(elapsed(3_600), "01:00:00");
        assert_eq!(elapsed(7_217), "02:00:17");
    }
}
