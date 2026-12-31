//! 단축키 받아쓰기의 상태 막대 창, 듣는 중, 받아쓰는 중, 넣은 결과, 넣지 못한 글의 복사 팝업, 취소와 실패를 보인다

use crate::{api, language::choice_label, shortcuts::Shortcuts};
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    cleanup::Outcome,
    dictation::{OpenArgs, Phase, ResolveArgs},
    insert::Delivery,
    ipc::{EmptyArgs, command},
    model::Download,
    permission::{OpenSettingsArgs, Permission},
    speech::LanguageChoice,
};
use std::time::Duration;

/// 호스트가 상태 막대 창에 여는 주소의 해시
const STATUS_HASH: &str = "#status";

/// 받아쓰기 단계를 다시 묻는 간격
const POLL_EVERY: Duration = Duration::from_millis(150);

/// 이 페이지가 상태 막대 창으로 열렸으면 참이다
pub fn requested() -> bool {
    web_sys::window()
        .and_then(|window| window.location().hash().ok())
        .is_some_and(|hash| hash == STATUS_HASH)
}

/// 녹음한 시간을 `분:초` 로 쓴다(예: `1:05`)
fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// 입력칸에 넣지 못해 복사 팝업을 띄울 때의 제목, 넣었거나 넣을 글이 없으면 `None`
const fn popup_title(delivery: Delivery) -> Option<&'static str> {
    match delivery {
        Delivery::NoField => Some("글을 넣을 입력칸이 없습니다"),
        Delivery::NoPermission => Some("손쉬운 사용 권한이 없어 넣지 못했습니다"),
        Delivery::Failed => Some("입력칸에 넣지 못했습니다"),
        Delivery::Unsupported => Some("이 운영체제에서는 입력칸에 넣지 못합니다"),
        Delivery::Empty | Delivery::Inserted | Delivery::Pasted => None,
    }
}

fn mic_icon() -> impl IntoView {
    view! {
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <rect x="5.5" y="1.5" width="5" height="8.5" rx="2.5" stroke="currentColor" stroke-width="1.5"></rect>
            <path d="M3 7.5a5 5 0 0 0 10 0M8 12.5v2" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"></path>
        </svg>
    }
}

fn check_icon() -> impl IntoView {
    view! {
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <circle cx="8" cy="8" r="6.25" stroke="currentColor" stroke-width="1.5"></circle>
            <path d="M5.2 8.2l1.9 1.9 3.7-3.9" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"></path>
        </svg>
    }
}

fn alert_icon() -> impl IntoView {
    view! {
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <circle cx="8" cy="8" r="6.25" stroke="currentColor" stroke-width="1.5"></circle>
            <path d="M8 4.6v4.2M8 11.2v.2" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"></path>
        </svg>
    }
}

fn lock_icon() -> impl IntoView {
    view! {
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <rect x="3.25" y="7" width="9.5" height="7" rx="1.5" stroke="currentColor" stroke-width="1.5"></rect>
            <path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" stroke="currentColor" stroke-width="1.5"></path>
        </svg>
    }
}

fn copy_icon() -> impl IntoView {
    view! {
        <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <rect x="5" y="5" width="8.5" height="9" rx="1.5" stroke="currentColor" stroke-width="1.5"></rect>
            <path d="M3 10.5V3.5A1.5 1.5 0 0 1 4.5 2H10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"></path>
        </svg>
    }
}

fn cancel_icon() -> impl IntoView {
    view! {
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <circle cx="8" cy="8" r="6.25" stroke="currentColor" stroke-width="1.5"></circle>
            <path d="M5.8 5.8l4.4 4.4M10.2 5.8l-4.4 4.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"></path>
        </svg>
    }
}

/// 상태 막대 단추가 부르는 command, 복사했는지와 command 오류를 화면에 남긴다
#[derive(Clone, Copy)]
struct Actions {
    copied: RwSignal<bool>,
    error: RwSignal<String>,
    version: RwSignal<u64>,
    pending: RwSignal<bool>,
}

impl Actions {
    fn clear(self) {
        self.version
            .update(|version| *version = version.wrapping_add(1));
        self.error.set(String::new());
        self.pending.set(false);
        self.copied.set(false);
    }

    fn send(self, action: impl Future<Output = Result<(), String>> + 'static, copying: bool) {
        if self.pending.get_untracked() {
            return;
        }
        let version = self.version.get_untracked();
        self.error.set(String::new());
        self.pending.set(true);
        spawn_local(async move {
            let result = action.await;
            if self.version.get_untracked() == version {
                self.pending.set(false);
                match result {
                    Ok(()) if copying => self.copied.set(true),
                    Ok(()) => {}
                    Err(message) => self.error.set(message),
                }
            }
        });
    }

    fn copy(self) {
        self.send(
            api::call_typed::<command::CopyDictation>(EmptyArgs {}),
            true,
        );
    }

    fn close(self) {
        self.send(
            api::call_typed::<command::CloseDictation>(EmptyArgs {}),
            false,
        );
    }

    fn resolve(self, token: u64, save: bool) {
        self.send(
            api::call_typed::<command::ResolveDictation>(ResolveArgs { token, save }),
            false,
        );
    }

    fn open_result(self, token: u64) {
        self.send(
            api::call_typed::<command::OpenDictation>(OpenArgs { token }),
            false,
        );
    }

    fn open_settings(self, permission: Permission) {
        self.send(
            api::call_typed::<command::OpenSettings>(OpenSettingsArgs { permission }),
            false,
        );
    }
}

/// 받아쓰기 단계 조회가 성공해도 사용자가 누른 단추의 오류는 다음 선택이나 단계 전환까지 보인다.
#[component]
pub fn StatusBar() -> impl IntoView {
    let phase = RwSignal::new(Phase::Idle);
    let language = RwSignal::new(None::<LanguageChoice>);
    let actions = Actions {
        copied: RwSignal::new(false),
        error: RwSignal::new(String::new()),
        version: RwSignal::new(0),
        pending: RwSignal::new(false),
    };
    let poll_error = RwSignal::new(String::new());
    let polling = RwSignal::new(false);
    let load_language = move || {
        spawn_local(async move {
            match api::call_typed::<command::GetLanguage>(EmptyArgs {}).await {
                Ok(choice) => language.set(choice),
                Err(message) => actions.error.set(message),
            }
        });
    };
    let poll = move || {
        if polling.get_untracked() {
            return;
        }
        polling.set(true);
        spawn_local(async move {
            let result = api::call_typed::<command::GetDictation>(EmptyArgs {}).await;
            polling.set(false);
            match result {
                Ok(response) => {
                    let next = response.phase;
                    let was_listening = matches!(phase.get_untracked(), Phase::Listening { .. });
                    if matches!(next, Phase::Listening { .. }) && !was_listening {
                        load_language();
                    }
                    poll_error.set(String::new());
                    if phase.with_untracked(|current| *current != next) {
                        actions.clear();
                        phase.set(next);
                    }
                }
                Err(message) => poll_error.set(message),
            }
        });
    };
    poll();
    if let Ok(timer) = set_interval_with_handle(poll, POLL_EVERY) {
        on_cleanup(move || timer.clear());
    }
    view! {
        <div class="status-bar" role="status" aria-label="받아쓰기 상태">
            <Show when=move || poll_error.with(String::is_empty) fallback=move || view! {
                <p class="status-failed" role="alert">{move || poll_error.get()}</p>
            }>
                {move || phase_view(phase.get(), language, actions)}
            </Show>
            <Show when=move || !actions.error.with(String::is_empty)>
                <p class="status-action-error" role="alert" aria-label="요청 오류">{move || actions.error.get()}</p>
            </Show>
        </div>
    }
}

fn model_message(download: &Download) -> String {
    match download {
        Download::Downloading { received, total } => format!(
            "받아쓰기 모델을 받는 중입니다({}%), 다 받으면 받아쓸 수 있습니다",
            crate::model::percent(*received, *total)
        ),
        Download::Verifying => "받아쓰기 모델을 확인하는 중입니다".into(),
        Download::WaitingForNetwork { .. } => {
            "인터넷에 연결되면 받아쓰기 모델을 이어받습니다".into()
        }
        Download::Paused { .. } => "보관함에서 받아쓰기 모델을 이어받으세요".into(),
        Download::Unavailable => "이 빌드에서는 새로 받아쓸 수 없습니다".into(),
        Download::Missing { .. } | Download::Failed { .. } => {
            "보관함에서 받아쓰기 모델을 내려받으세요".into()
        }
        Download::Ready => "받아쓰기 준비 완료".into(),
    }
}

fn recovery_view(token: u64, message: String, actions: Actions) -> AnyView {
    view! {
        <section class="status-popup" aria-label="저장하지 못한 녹음">
            <strong>"녹음을 보관하고 있습니다"</strong>
            <p class="status-recovery-reason" role="alert">{message}</p>
            <div class="status-actions">
                <button disabled=move || actions.pending.get() on:click=move |_| actions.resolve(token,false)>"녹음 취소"</button>
                <button class="primary" disabled=move || actions.pending.get() on:click=move |_| actions.resolve(token,true)>"다시 저장"</button>
            </div>
        </section>
    }.into_any()
}

fn language_chip(language: RwSignal<Option<LanguageChoice>>) -> impl IntoView {
    view! {
        <span class="status-language" aria-label="받아쓰기 언어">
            {move || choice_label(language.get().as_ref())}
        </span>
    }
}

/// 받아쓰기 단계 하나의 화면(시안 01~06)
fn phase_view(
    phase: Phase,
    language: RwSignal<Option<LanguageChoice>>,
    actions: Actions,
) -> AnyView {
    match phase {
        Phase::Idle => view! {
            <div class="status-row"><p class="status-quiet">"받아쓰기 대기"</p></div>
        }
        .into_any(),
        Phase::Preparing => view! {
            <div class="status-row"><span class="status-icon">{mic_icon()}</span><strong>"마이크 준비 중"</strong></div>
            <p class="status-hint">"마이크가 준비되면 말하세요. 준비 중에 끝내면 저장하지 않습니다."</p>
        }.into_any(),
        Phase::Stopping => view! {
            <div class="status-row"><strong>"녹음을 마무리하는 중"</strong></div>
        }.into_any(),
        Phase::ModelPending { download } => view! {
            <div class="status-row"><p class="status-quiet">{model_message(&download)}</p>
                <button class="status-close" aria-label="닫기" on:click=move |_| actions.close()>"×"</button>
            </div>
        }.into_any(),
        Phase::MicrophoneDenied => view! {
            <div class="status-actions">
                <p class="status-failed" role="alert">"마이크 권한을 허용하세요"</p>
                <button on:click=move |_| actions.open_settings(Permission::Microphone)>"시스템 설정 열기"</button>
                <button class="status-close" aria-label="닫기" on:click=move |_| actions.close()>"×"</button>
            </div>
        }.into_any(),
        Phase::SavePending {token,message} => recovery_view(token, message, actions),
        Phase::Listening { elapsed_seconds, tenth, level, cancel_error } => view! {
            <div class="status-row">
                <span class="status-icon">{mic_icon()}</span>
                {level.map(|peak| view! { <meter class="status-level" aria-label="마이크 음량" min="0" max="100" value=peak></meter> })}
                <strong>"듣는 중"</strong>
                <span class="mono status-clock" aria-label="녹음 시간">{clock(elapsed_seconds)}{tenth.map(|part| format!(".{part}"))}</span>
                {language_chip(language)}
            </div>
            {match cancel_error {
                Some(error) => view! {
                    <p class="status-hint warning" role="alert" title=error>
                        {format!("Esc 취소 키를 등록하지 못했습니다. {}로 녹음을 끝내세요.", Shortcuts::here().dictate)}
                    </p>
                }.into_any(),
                None => view! { <p class="status-hint">{Shortcuts::here().listening_hint()}</p> }.into_any(),
            }}
        }
        .into_any(),
        Phase::Transcribing { latest } => {
            let showing = latest.is_some();
            view! {
            <div class="status-row">
                <span class="status-icon">{mic_icon()}</span>
                <strong>"받아쓰는 중"</strong>
                <span class="status-dots" aria-hidden="true"><i></i><i></i><i></i></span>
                <span class="status-spacer"></span>
                {language_chip(language)}
            </div>
            <p class="status-hint" class:completed-line=showing>
                {latest.unwrap_or_else(|| "끝나면 커서가 있던 입력칸에 넣습니다".into())}
            </p>
            }.into_any()
        },
        Phase::Cleaning => view! {
            <div class="status-row">
                <span class="status-icon">{mic_icon()}</span>
                <strong>"정리하는 중"</strong>
                <span class="status-dots" aria-hidden="true"><i></i><i></i><i></i></span>
                <span class="status-spacer"></span>
                {language_chip(language)}
            </div>
            <p class="status-hint">"이 컴퓨터에서 말버릇과 문장 부호를 정리합니다"</p>
        }.into_any(),
        Phase::Done { text, .. } if text.is_empty() => view! {
            <div class="status-row"><p class="status-quiet">"들린 말이 없습니다"</p></div>
        }
        .into_any(),
        Phase::Done { text, delivery, token, original, outcome } => match popup_title(delivery) {
            None => inserted(text, original, outcome, token, actions),
            Some(heading) => view! { <CopyPopup heading text delivery actions/> }.into_any(),
        },
        Phase::Cancelled => view! {
            <div class="status-row">
                <span class="status-icon is-muted">{cancel_icon()}</span>
                <p class="status-quiet">"받아쓰기를 취소했습니다, 저장하지 않았습니다"</p>
            </div>
        }
        .into_any(),
        Phase::Failed { message } => view! {
            <div class="status-row">
                <span class="status-icon is-danger">{alert_icon()}</span>
                <p class="status-failed" role="alert">{message}</p>
                <button type="button" class="status-close" aria-label="닫기" on:click=move |_| actions.close()>"×"</button>
            </div>
        }
        .into_any(),
    }
}

fn inserted(
    text: String,
    original: Option<String>,
    outcome: Option<Outcome>,
    token: Option<u64>,
    actions: Actions,
) -> AnyView {
    let show_raw = RwSignal::new(false);
    let title = match outcome {
        None | Some(Outcome::Cleaned) => "입력칸에 넣었습니다",
        Some(_) => "받아쓴 그대로 넣었습니다",
    };
    let can_compare = original.is_some();
    view! {
        <div class="status-row">
            <span class="status-icon">{check_icon()}</span>
            <strong>{title}</strong>
            <span class="status-spacer"></span>
            <Show when=move || can_compare>
                <button class="status-open" aria-pressed=move || show_raw.get().to_string()
                    on:click=move |_| show_raw.update(|raw| *raw = !*raw)>
                    {move || if show_raw.get() { "정리본 보기" } else { "원문 보기" }}
                </button>
            </Show>
            {token.map(|token| view! {
                <button type="button" class="status-open" disabled=move || actions.pending.get()
                    on:click=move |_| actions.open_result(token)>"보관함에서 보기"</button>
            })}
        </div>
        <p class="status-inserted" dir="auto">{move || {
            if show_raw.get() { original.clone().unwrap_or_else(|| text.clone()) } else { text.clone() }
        }}</p>
    }.into_any()
}

/// 입력칸에 넣지 못한 마지막 받아쓴 글의 복사 팝업(D6), 다음 받아쓰기나 닫기까지 떠 있다
#[component]
fn CopyPopup(
    heading: &'static str,
    text: String,
    delivery: Delivery,
    actions: Actions,
) -> impl IntoView {
    view! {
        <section class="status-popup" aria-label="넣지 못한 받아쓰기">
            <header class="status-row">
                <span class="status-glyph">
                    {if delivery == Delivery::NoPermission { lock_icon().into_any() } else { alert_icon().into_any() }}
                </span>
                <strong>{heading}</strong>
                <button type="button" class="status-close" aria-label="닫기" on:click=move |_| actions.close()>"×"</button>
            </header>
            <p class="status-copy-text">{text}</p>
            <div class="status-actions">
                <Show when=move || delivery == Delivery::NoPermission>
                    <button type="button" class="primary"
                        on:click=move |_| actions.open_settings(Permission::Accessibility)>"시스템 설정 열기"</button>
                </Show>
                <button type="button" class:is-copied=move || actions.copied.get() on:click=move |_| actions.copy()>
                    {move || if actions.copied.get() { check_icon().into_any() } else { copy_icon().into_any() }}
                    {move || if actions.copied.get() { "복사했습니다" } else { "복사" }}
                </button>
            </div>
            <p class="status-footnote">{Shortcuts::here().paste_last_hint()}</p>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::{clock, popup_title};
    use seamone_core::insert::Delivery;

    #[test]
    fn the_clock_shows_minutes_and_two_digit_seconds() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(5), "0:05");
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(600), "10:00");
    }

    #[test]
    fn only_undelivered_text_gets_a_copy_popup_title() {
        for delivery in [
            Delivery::Empty,
            Delivery::Inserted,
            Delivery::Pasted,
            Delivery::NoPermission,
            Delivery::NoField,
            Delivery::Failed,
            Delivery::Unsupported,
        ] {
            assert_eq!(
                popup_title(delivery).is_some(),
                delivery.offers_copy(),
                "{delivery:?}"
            );
        }
    }
}
