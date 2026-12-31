//! First-run model download as the host reports it; the UI only reads the state and sends actions.
use crate::api;
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    ipc::{EmptyArgs, command},
    model::{Action, ControlArgs, Download},
};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
pub(crate) struct ModelSetup {
    pub state: RwSignal<Option<Download>>,
    pub error: RwSignal<String>,
    /// Bytes per second, smoothed over the last polls.
    rate: RwSignal<f64>,
    polling: RwSignal<bool>,
    /// The last status request failed; the next successful one clears its reason.
    poll_failed: RwSignal<bool>,
    sending: RwSignal<bool>,
}

impl ModelSetup {
    pub(crate) fn new() -> Self {
        Self {
            state: RwSignal::new(None),
            error: RwSignal::new(String::new()),
            rate: RwSignal::new(0.0),
            polling: RwSignal::new(false),
            poll_failed: RwSignal::new(false),
            sending: RwSignal::new(false),
        }
    }

    /// Reads the state now and again every half second while the host can change it on its own.
    pub(crate) fn watch(self) {
        self.poll();
        if let Ok(timer) = set_interval_with_handle(
            move || {
                if self.wants_poll_untracked() {
                    self.poll();
                }
            },
            POLL,
        ) {
            on_cleanup(move || timer.clear());
        }
    }

    /// Only a running transfer or check moves by itself; the other states wait for an action,
    /// and a refused first request waits for `recheck`.
    fn wants_poll_untracked(self) -> bool {
        self.state.with_untracked(|state| match state {
            None => self.error.with_untracked(String::is_empty),
            Some(state) => matches!(
                state,
                Download::Downloading { .. }
                    | Download::WaitingForNetwork { .. }
                    | Download::Verifying
            ),
        })
    }

    /// True when the host refused the first status request, so no card can show the reason.
    pub(crate) fn unreachable(self) -> bool {
        self.state.with(Option::is_none) && !self.error.with(String::is_empty)
    }

    /// Clears the refused status request and asks the host again; polling resumes on success.
    pub(crate) fn recheck(self) {
        self.error.set(String::new());
        self.poll_failed.set(false);
        self.poll();
    }

    /// True only after the host has reported a usable model.
    pub(crate) fn ready(self) -> bool {
        self.state
            .with(|state| matches!(state, Some(Download::Ready)))
    }

    /// True once the host has said this build can transcribe but the model is not usable yet.
    pub(crate) fn blocks_transcription(self) -> bool {
        self.state.with(|state| {
            state
                .as_ref()
                .is_some_and(|state| !matches!(state, Download::Ready | Download::Unavailable))
        })
    }

    pub(crate) fn sending(self) -> bool {
        self.sending.get()
    }

    fn poll(self) {
        if self.polling.get_untracked() {
            return;
        }
        self.polling.set(true);
        spawn_local(async move {
            let result = api::call_typed::<command::GetModelDownload>(EmptyArgs {}).await;
            self.polling.set(false);
            self.receive(result, Some(POLL));
        });
    }

    pub(crate) fn control(self, action: Action) {
        if self.sending.get_untracked() {
            return;
        }
        self.sending.set(true);
        self.error.set(String::new());
        self.poll_failed.set(false);
        spawn_local(async move {
            let result =
                api::call_typed::<command::ControlModelDownload>(ControlArgs { action }).await;
            self.sending.set(false);
            self.receive(result, None);
        });
    }

    /// Applies a reply; `since` is the time from the previous poll and feeds the speed estimate,
    /// and `None` marks the reply to an action, whose error stays until the next action.
    pub(crate) fn receive(self, result: Result<Download, String>, since: Option<Duration>) {
        match result {
            Ok(next) => {
                if since.is_some() && self.poll_failed.get_untracked() {
                    self.poll_failed.set(false);
                    self.error.set(String::new());
                }
                let previous = self
                    .state
                    .get_untracked()
                    .and_then(|state| state.progress());
                if let (Some(since), Some((before, _)), Download::Downloading { received, .. }) =
                    (since, previous, &next)
                {
                    let sample = seamone_core::sample_count_as_f64(received.saturating_sub(before))
                        / since.as_secs_f64();
                    self.rate.update(|rate| {
                        *rate = if *rate <= 0.0 {
                            sample
                        } else {
                            *rate * 0.8 + sample * 0.2
                        };
                    });
                } else if !matches!(next, Download::Downloading { .. }) {
                    self.rate.set(0.0);
                }
                if self
                    .state
                    .with_untracked(|state| state.as_ref() != Some(&next))
                {
                    self.state.set(Some(next));
                }
            }
            Err(error) => {
                self.poll_failed.set(since.is_some());
                self.error.set(error);
            }
        }
    }

    pub(crate) fn remaining(self) -> Option<String> {
        let rate = self.rate.get();
        let (received, total) = self.state.with(|state| match state {
            Some(Download::Downloading { received, total }) => Some((*received, *total)),
            _ => None,
        })?;
        remaining_label(total.saturating_sub(received), rate)
    }
}

pub(crate) fn remaining_label(left: u64, rate: f64) -> Option<String> {
    if rate < 1.0 {
        return None;
    }
    let seconds = seamone_core::sample_count_as_f64(left) / rate;
    Some(if seconds < 60.0 {
        "1분 안에 끝남".into()
    } else {
        format!("약 {}분 남음", (seconds / 60.0).ceil())
    })
}

pub(crate) fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes + 500_000) / 1_000_000)
}

pub(crate) fn percent(received: u64, total: u64) -> u64 {
    received
        .min(total)
        .saturating_mul(100)
        .checked_div(total)
        .unwrap_or(0)
}

fn tone(state: Option<&Download>) -> &'static str {
    match state {
        Some(Download::Failed { .. }) => "is-failed",
        Some(Download::WaitingForNetwork { .. } | Download::Paused { .. }) => "is-waiting",
        _ => "",
    }
}

fn badge(state: Option<&Download>) -> Option<(&'static str, &'static str)> {
    match state {
        Some(Download::Failed { .. }) => Some(("badge error", "내려받기 실패")),
        Some(Download::WaitingForNetwork { .. }) => Some(("badge muted", "오프라인 상태")),
        Some(Download::Paused { .. }) => Some(("badge muted", "일시 정지됨")),
        _ => None,
    }
}

fn headline(state: Option<&Download>) -> &'static str {
    match state {
        Some(Download::Failed { .. }) => "모델을 내려받지 못했습니다",
        Some(Download::WaitingForNetwork { .. }) => "인터넷 연결을 기다리고 있습니다",
        Some(Download::Paused { .. }) => "내려받기를 잠시 멈췄습니다",
        Some(Download::Missing { .. }) => "음성 인식 모델이 필요합니다",
        Some(Download::Verifying) => "모델 파일을 확인하고 있습니다",
        Some(Download::Ready) => "받아쓰기 준비 완료",
        Some(Download::Unavailable) => "이 빌드에서는 새로 받아쓸 수 없습니다",
        Some(Download::Downloading { .. }) => "받아쓰기를 준비하고 있어요",
        None => "모델 상태 확인",
    }
}

fn explanation(state: Option<&Download>) -> String {
    match state {
        Some(Download::Failed {
            reason,
            received,
            total,
        }) => {
            let from = if *received == 0 {
                "처음부터 다시 받습니다"
            } else if received >= total {
                "받은 파일을 다시 확인합니다"
            } else {
                "받은 곳부터 이어받습니다"
            };
            format!("{reason} '다시 시도'를 누르면 {from}.")
        }
        Some(Download::WaitingForNetwork { .. }) => {
            "처음 음성 인식 모델을 받을 때만 인터넷이 필요합니다. 연결되면 멈춘 곳부터 자동으로 이어받습니다.".into()
        }
        Some(Download::Paused { .. }) => "'이어 받기'를 누르면 멈춘 곳부터 다시 받습니다.".into(),
        Some(Download::Missing { total, .. }) => format!(
            "받아쓰기를 하려면 Whisper small 모델({})을 한 번 내려받아야 합니다. 받던 파일을 지웠다면 '내려받기'를 누르거나 앱을 다시 열면 처음부터 받습니다.",
            megabytes(*total)
        ),
        Some(Download::Verifying) => {
            "받은 파일이 공식 모델과 같은지 확인한 뒤 받아쓰기를 열어 둡니다.".into()
        }
        Some(Download::Ready) => "인터넷 없이 이 기기에서 받아쓸 수 있습니다.".into(),
        Some(Download::Unavailable) => "음성 파일을 가져와 듣고 보관할 수 있습니다.".into(),
        Some(Download::Downloading { .. }) => "처음 한 번만 음성 인식 모델을 받아 두면 이후에는 인터넷 없이 동작합니다.".into(),
        None => String::new(),
    }
}

fn side(state: Option<&Download>, remaining: Option<String>) -> String {
    match state {
        Some(Download::Failed { .. }) => "멈춤".to_owned(),
        Some(Download::WaitingForNetwork { .. }) => "연결 대기 중".to_owned(),
        Some(Download::Paused { .. }) => "일시 정지".to_owned(),
        _ => remaining.unwrap_or_default(),
    }
}

fn primary(state: Option<&Download>) -> Option<&'static str> {
    match state {
        Some(Download::Failed { .. }) => Some("다시 시도"),
        Some(Download::WaitingForNetwork { .. }) => Some("연결 다시 확인"),
        Some(Download::Paused { .. }) => Some("이어 받기"),
        Some(Download::Missing { .. }) => Some("내려받기"),
        _ => None,
    }
}

const fn can_pause(state: Option<&Download>) -> bool {
    matches!(state, Some(Download::Downloading { .. }))
}

const fn can_cancel(state: Option<&Download>) -> bool {
    matches!(
        state,
        Some(
            Download::Downloading { .. }
                | Download::Paused { .. }
                | Download::WaitingForNetwork { .. }
                | Download::Failed { .. }
        )
    )
}

/// One card for every unfinished state; `compact` drops the privacy footer for the library banner.
#[component]
pub(crate) fn ModelCard(model: ModelSetup, compact: bool) -> impl IntoView {
    let read =
        move |pick: fn(Option<&Download>) -> bool| model.state.with(|state| pick(state.as_ref()));
    view! {
        <article class=move || format!("model-card {}", model.state.with(|state| tone(state.as_ref()))) class:compact=compact
            aria-labelledby="model-heading" aria-busy=move || read(can_pause).to_string()>
            <div class="model-card-head">
                {move || model.state.with(|state| badge(state.as_ref())).map(|(class, text)| view! { <span class=class>{text}</span> })}
                <span class="chip">"Whisper small"</span>
                <Show when=move || read(can_pause)>
                    <span class="model-percent">{move || model.state.with(|state| state.as_ref().and_then(Download::progress)).map(|(r, t)| format!("{}%", percent(r, t)))}</span>
                </Show>
            </div>
            <h2 id="model-heading">{move || model.state.with(|state| headline(state.as_ref()))}</h2>
            <p class="model-explanation">{move || model.state.with(|state| explanation(state.as_ref()))}</p>
            <ModelProgress model/>
            <div class="toolbar">
                {move || model.state.with(|state| primary(state.as_ref())).map(|label| view! {
                    <button class="primary" disabled=move || model.sending() on:click=move |_| model.control(Action::Start)>{label}</button>
                })}
                <Show when=move || read(can_pause)>
                    <button disabled=move || model.sending() on:click=move |_| model.control(Action::Pause)>"일시 정지"</button>
                </Show>
                <Show when=move || read(can_cancel)>
                    <button disabled=move || model.sending() on:click=move |_| model.control(Action::Cancel)>"취소"</button>
                </Show>
                <Show when=move || model.unreachable()>
                    <button on:click=move |_| model.recheck()>"모델 상태 다시 확인"</button>
                </Show>
            </div>
            <Show when=move || !model.error.with(String::is_empty)>
                <p class="error" role="alert">{move || model.error.get()}</p>
            </Show>
            <Show when=move || !compact>
                <footer class="model-footer">
                    <p class="privacy-line">"음성과 글은 이 컴퓨터 밖으로 나가지 않습니다."</p>
                </footer>
            </Show>
        </article>
    }
}

#[component]
fn ModelProgress(model: ModelSetup) -> impl IntoView {
    let progress = move || {
        model
            .state
            .with(|state| state.as_ref().and_then(Download::progress))
    };
    let shown = move || {
        model.state.with(|state| can_pause(state.as_ref()))
            || progress().is_some_and(|(received, _)| received > 0)
    };
    let value = move || progress().map_or(0, |(received, total)| percent(received, total));
    view! {
        <Show when=shown>
            <div class="model-progress">
                <div class="progress-track" role="progressbar" aria-label="모델 내려받기 진행률"
                    aria-valuemin="0" aria-valuemax="100" aria-valuenow=move || value().to_string()>
                    <div class="progress-fill" style=move || format!("width:{}%", value())></div>
                </div>
                <div class="model-progress-text">
                    <span class="mono">{move || progress().map(|(r, t)| format!("{} / {}", megabytes(r), megabytes(t)))}</span>
                    <span>{move || model.state.with(|state| side(state.as_ref(), model.remaining()))}</span>
                </div>
            </div>
        </Show>
        <Show when=move || model.state.with(|state| matches!(state, Some(Download::Verifying)))>
            <div class="progress-track is-indeterminate" role="progressbar" aria-label="모델 확인 중"><div class="progress-fill"></div></div>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_view::owner;

    fn render(model: ModelSetup) -> String {
        untrack(|| view! { <ModelCard model compact=false/> }.to_html())
    }

    #[test]
    fn sizes_and_time_left_read_like_the_design() {
        assert_eq!(megabytes(487_601_967), "488 MB");
        assert_eq!(megabytes(303_000_000), "303 MB");
        assert_eq!(percent(303, 488), 62);
        assert_eq!(percent(5, 0), 0);
        assert_eq!(remaining_label(100, 0.0), None);
        assert_eq!(
            remaining_label(185_000_000, 3_000_000.0).as_deref(),
            Some("약 2분 남음")
        );
        assert_eq!(
            remaining_label(1_000, 3_000_000.0).as_deref(),
            Some("1분 안에 끝남")
        );
    }

    #[test]
    fn a_refused_status_request_stops_polling_and_keeps_the_reason() {
        owner().with(|| {
            let model = ModelSetup::new();
            assert!(model.wants_poll_untracked());
            model.receive(
                Err("get_model_download 권한이 없습니다.".into()),
                Some(POLL),
            );
            assert!(untrack(|| model.unreachable()));
            assert!(!model.wants_poll_untracked());
            assert!(!untrack(|| model.blocks_transcription()));
            model.receive(
                Ok(Download::Missing {
                    received: 0,
                    total: 1,
                }),
                Some(POLL),
            );
            assert!(!untrack(|| model.unreachable()));
            assert!(!model.wants_poll_untracked());
            assert!(!untrack(|| model.ready()));
        });
    }

    #[test]
    fn polling_runs_only_while_the_host_can_change_the_state_by_itself() {
        owner().with(|| {
            let model = ModelSetup::new();
            let total = 9;
            for (state, polls) in [
                (Download::Downloading { received: 1, total }, true),
                (Download::WaitingForNetwork { received: 1, total }, true),
                (Download::Verifying, true),
                (Download::Missing { received: 0, total }, false),
                (Download::Paused { received: 1, total }, false),
                (
                    Download::Failed {
                        received: 1,
                        total,
                        reason: "404".into(),
                    },
                    false,
                ),
                (Download::Ready, false),
                (Download::Unavailable, false),
            ] {
                model.receive(Ok(state.clone()), Some(POLL));
                assert_eq!(model.wants_poll_untracked(), polls, "{state:?}");
            }
            assert!(!untrack(|| model.ready()));
            model.receive(Ok(Download::Ready), Some(POLL));
            assert!(untrack(|| model.ready()));
        });
    }

    #[test]
    fn a_later_status_reply_clears_a_status_error_but_not_an_action_error() {
        owner().with(|| {
            let model = ModelSetup::new();
            let running = Download::Downloading {
                received: 1,
                total: 9,
            };
            model.receive(Ok(running.clone()), Some(POLL));
            model.receive(Err("상태 조회 실패".into()), Some(POLL));
            assert_eq!(model.error.get_untracked(), "상태 조회 실패");
            assert!(model.wants_poll_untracked());
            model.receive(Ok(running.clone()), Some(POLL));
            assert_eq!(model.error.get_untracked(), "");
            model.receive(Err("일시 정지 요청 실패".into()), None);
            model.receive(Ok(running), Some(POLL));
            assert_eq!(model.error.get_untracked(), "일시 정지 요청 실패");
        });
    }

    #[test]
    fn each_unfinished_state_offers_only_its_own_actions() {
        owner().with(|| {
            let model = ModelSetup::new();
            let total = 488_000_000;
            model.receive(
                Ok(Download::Downloading {
                    received: 303_000_000,
                    total,
                }),
                None,
            );
            let running = render(model);
            assert!(running.contains("받아쓰기를 준비하고 있어요"));
            assert!(running.contains("62%"));
            assert!(running.contains("303 MB / 488 MB"));
            assert!(running.contains("일시 정지") && running.contains("취소"));
            assert!(!running.contains("다시 시도"));
            model.receive(
                Ok(Download::WaitingForNetwork {
                    received: 303_000_000,
                    total,
                }),
                None,
            );
            let offline = render(model);
            assert!(offline.contains("인터넷 연결을 기다리고 있습니다"));
            assert!(offline.contains("연결 다시 확인") && offline.contains("연결 대기 중"));
            assert!(!offline.contains(">일시 정지<"));
            model.receive(
                Ok(Download::Failed {
                    received: 303_000_000,
                    total,
                    reason: "서버 오류입니다.".into(),
                }),
                None,
            );
            let failed = render(model);
            assert!(failed.contains("모델을 내려받지 못했습니다"));
            assert!(
                failed.contains("서버 오류입니다. '다시 시도'를 누르면 받은 곳부터 이어받습니다.")
            );
            assert!(failed.contains("다시 시도") && failed.contains("멈춤"));
            model.receive(
                Ok(Download::Failed {
                    received: 0,
                    total,
                    reason: "SHA-256이 다릅니다. 받은 파일은 지웠습니다.".into(),
                }),
                None,
            );
            let rejected = render(model);
            assert!(
                rejected.contains(
                    "받은 파일은 지웠습니다. '다시 시도'를 누르면 처음부터 다시 받습니다."
                )
            );
            assert!(!rejected.contains("이어받습니다"));
            model.receive(
                Ok(Download::Failed {
                    received: total,
                    total,
                    reason: "모델 경로를 저장하지 못했습니다.".into(),
                }),
                None,
            );
            let kept = render(model);
            assert!(kept.contains(
                "모델 경로를 저장하지 못했습니다. '다시 시도'를 누르면 받은 파일을 다시 확인합니다."
            ));
            model.receive(Ok(Download::Missing { received: 0, total }), None);
            let missing = render(model);
            assert!(missing.contains("내려받기") && !missing.contains("취소"));
            assert!(missing.contains("Whisper small 모델(488 MB)"));
            assert!(untrack(|| model.blocks_transcription()));
            model.receive(Ok(Download::Ready), None);
            assert!(!untrack(|| model.blocks_transcription()));
        });
    }

    #[test]
    fn speed_comes_only_from_consecutive_downloading_polls() {
        owner().with(|| {
            let model = ModelSetup::new();
            let total = 200_000_000;
            model.receive(Ok(Download::Downloading { received: 0, total }), Some(POLL));
            assert_eq!(untrack(|| model.remaining()), None);
            model.receive(
                Ok(Download::Downloading {
                    received: 1_000_000,
                    total,
                }),
                Some(POLL),
            );
            assert_eq!(
                untrack(|| model.remaining()).as_deref(),
                Some("약 2분 남음")
            );
            model.receive(
                Ok(Download::Paused {
                    received: 1_000_000,
                    total,
                }),
                Some(POLL),
            );
            model.receive(
                Ok(Download::Downloading {
                    received: 1_000_000,
                    total,
                }),
                Some(POLL),
            );
            assert_eq!(untrack(|| model.remaining()), None);
            model.receive(Err("조회 실패".into()), Some(POLL));
            assert_eq!(model.error.get_untracked(), "조회 실패");
        });
    }
}
