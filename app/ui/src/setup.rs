//! 첫 실행 단계(언어 고르기, 모델 받기, 권한, 단축키와 연습), 머리 막대가 지금 단계와 진행을 보이고 단계를 넘길 때마다 보관함에 적는다

use crate::{
    api,
    capture::Microphone,
    language::{LanguageError, LanguagePicker, LanguageSetting, LoadState},
    model::{ModelCard, ModelSetup},
    onboarding::PrivacyButton,
    shortcuts::Shortcuts,
};
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    dictation::Options,
    ipc::{EmptyArgs, command},
    permission::{Access, OpenSettingsArgs, Permission, Permissions},
    setup::{Offer, SetSetupArgs, Step},
    speech::{LANGUAGES, LanguageChoice},
};
use std::time::Duration;

/// 권한 단계에 있는 동안 사용자가 시스템 설정에서 켠 권한을 다시 읽는 간격
const PERMISSION_POLL: Duration = Duration::from_secs(1);

/// 머리 막대에 보일 단계 이름
const fn label(step: Step) -> &'static str {
    match step {
        Step::Language => "언어 고르기",
        Step::Model => "모델 받기",
        Step::Permissions => "권한",
        Step::Practice => "단축키와 연습",
        Step::Done => "",
    }
}

/// 녹음을 지원하는 데스크톱에서만 단축키와 운영체제 권한을 조회한다
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Device {
    Unknown,
    Desktop(Permissions),
    Other,
}

impl Device {
    const fn offer(self) -> Option<Offer> {
        match self {
            Self::Unknown => None,
            Self::Desktop(permissions) => Some(Offer {
                permissions: permissions.needs_step(),
                practice: true,
            }),
            Self::Other => Some(Offer {
                permissions: false,
                practice: false,
            }),
        }
    }
}

/// 보관함에 적힌 첫 실행 단계와 이 기기에서 보일 단계
#[derive(Clone, Copy)]
pub struct Setup {
    stored: RwSignal<Option<Step>>,
    device: RwSignal<Device>,
    saving: RwSignal<bool>,
    error: RwSignal<String>,
    polling: RwSignal<bool>,
    permission_error: RwSignal<String>,
}

impl Setup {
    pub fn new() -> Self {
        Self {
            stored: RwSignal::new(None),
            device: RwSignal::new(Device::Unknown),
            saving: RwSignal::new(false),
            error: RwSignal::new(String::new()),
            polling: RwSignal::new(false),
            permission_error: RwSignal::new(String::new()),
        }
    }

    pub fn load(self, microphone: Microphone) {
        self.read_step();
        Effect::new(move |_| match microphone.supported.get() {
            Some(Ok(false)) => self.device.set(Device::Other),
            Some(Ok(true)) => self.read_permissions(),
            _ => {}
        });
    }

    fn read_step(self) {
        self.error.set(String::new());
        spawn_local(async move {
            match api::call_typed::<command::GetSetup>(EmptyArgs {}).await {
                Ok(step) => self.stored.set(Some(step)),
                Err(error) => self
                    .error
                    .set(format!("첫 실행 단계를 읽지 못했습니다. {error}")),
            }
        });
    }

    fn read_permissions(self) {
        if self.polling.get_untracked() {
            return;
        }
        self.polling.set(true);
        spawn_local(async move {
            let reply = api::call_typed::<command::GetPermissions>(EmptyArgs {}).await;
            self.polling.set(false);
            self.receive_permissions(reply);
        });
    }

    fn receive_permissions(self, reply: Result<Permissions, String>) {
        match reply {
            Ok(permissions) => {
                self.permission_error.set(String::new());
                self.device.set(Device::Desktop(permissions));
            }
            Err(error) => self
                .permission_error
                .set(format!("권한을 확인하지 못했습니다. {error}")),
        }
    }

    fn retry(self, microphone: Microphone) {
        if !self.error.with_untracked(String::is_empty) {
            self.read_step();
        }
        if matches!(microphone.supported.get_untracked(), Some(Err(_))) {
            microphone.retry_support();
        } else if !self.permission_error.with_untracked(String::is_empty) {
            self.read_permissions();
        }
    }

    /// 권한 단계에 있는 동안 권한을 되풀이해 읽는다, 단계를 떠나면 멈춘다
    fn watch_permissions(self) {
        self.read_permissions();
        if let Ok(timer) =
            set_interval_with_handle(move || self.read_permissions(), PERMISSION_POLL)
        {
            on_cleanup(move || timer.clear());
        }
    }

    fn offer(self) -> Option<Offer> {
        self.device.get().offer()
    }

    fn permissions(self) -> Option<Permissions> {
        match self.device.get() {
            Device::Desktop(permissions) => Some(permissions),
            Device::Unknown | Device::Other => None,
        }
    }

    /// 지금 보일 단계, 보관함의 단계와 기기를 알기 전에는 `None` 이다
    pub fn current(self) -> Option<Step> {
        Some(self.stored.get()?.shown(self.offer()?))
    }

    pub fn finished(self) -> bool {
        self.stored.get() == Some(Step::Done) || self.current() == Some(Step::Done)
    }

    fn begin(self) -> bool {
        if self.saving.get_untracked() {
            return false;
        }
        self.saving.set(true);
        self.error.set(String::new());
        true
    }

    fn next_untracked(self) -> Option<Step> {
        let offer = self.device.get_untracked().offer()?;
        Some(self.stored.get_untracked()?.shown(offer).next(offer))
    }

    /// 다음 단계를 보관함에 적은 뒤 `then` 을 부른다, 적지 못하면 지금 단계에 남아 까닭을 보인다
    fn save_next(self, then: impl FnOnce(Step) + 'static) {
        let Some(next) = self.next_untracked() else {
            return;
        };
        if !self.begin() {
            return;
        }
        spawn_local(async move {
            let result = api::call_typed::<command::SetSetup>(SetSetupArgs { step: next }).await;
            self.saving.set(false);
            match result {
                Ok(()) => then(next),
                Err(error) => self
                    .error
                    .set(format!("다음 단계로 넘어가지 못했습니다. {error}")),
            }
        });
    }

    fn advance(self, on_finish: Callback<()>) {
        self.save_next(move |next| {
            self.stored.set(Some(next));
            if next == Step::Done {
                on_finish.run(());
            }
        });
    }

    /// 다음 단계를 먼저 적고 언어를 저장한다, 언어를 저장하기 전에 앱이 닫혀도 언어를 고르지 않았으니 언어 단계부터 다시 보인다
    fn finish_language(self, language: LanguageSetting, choice: LanguageChoice) {
        self.save_next(move |next| {
            language.choose(
                choice,
                Some(Callback::new(move |()| self.stored.set(Some(next)))),
            );
        });
    }

    fn open_settings(self, permission: Permission) {
        self.error.set(String::new());
        spawn_local(async move {
            if let Err(error) =
                api::call_typed::<command::OpenSettings>(OpenSettingsArgs { permission }).await
            {
                self.error
                    .set(format!("시스템 설정을 열지 못했습니다. {error}"));
            }
        });
    }
}

#[component]
pub fn SetupScreen(
    setup: Setup,
    language: LanguageSetting,
    model: ModelSetup,
    show_info: RwSignal<bool>,
    microphone: Microphone,
    on_finish: Callback<()>,
) -> impl IntoView {
    let step = Memo::new(move |_| setup.current().unwrap_or(Step::Done));
    let on_next = Callback::new(move |()| setup.advance(on_finish));
    view! {
        <div class="setup-screen">
            <Show when=move || step.get() != Step::Done>
                <SetupHeader setup step show_info/>
            </Show>
            <main class="setup-body" aria-label="첫 실행 설정">
                {move || match step.get() {
                    Step::Language => view! { <LanguageStep setup language/> }.into_any(),
                    Step::Model => view! { <ModelStep setup model on_next/> }.into_any(),
                    Step::Permissions => view! { <PermissionStep setup on_next/> }.into_any(),
                    Step::Practice => view! { <PracticeStep setup on_next/> }.into_any(),
                    Step::Done => view! { <SetupLoading setup microphone/> }.into_any(),
                }}
            </main>
        </div>
    }
}

#[component]
fn SetupLoading(setup: Setup, microphone: Microphone) -> impl IntoView {
    let error = move || {
        let message = setup.error.get();
        if !message.is_empty() {
            return message;
        }
        if let Some(Err(error)) = microphone.supported.get() {
            return format!("녹음 지원 여부를 확인하지 못했습니다. {error}");
        }
        setup.permission_error.get()
    };
    view! {
        <section class="setup-step">
            <Show when=move || !error().is_empty() fallback=|| view! { <p role="status">"첫 실행 설정을 불러오는 중입니다"</p> }>
                <p role="alert" class="error">{error}</p>
                <button disabled=move || setup.polling.get() on:click=move |_| setup.retry(microphone)>"다시 확인"</button>
            </Show>
        </section>
    }
}

#[component]
fn SetupHeader(setup: Setup, step: Memo<Step>, show_info: RwSignal<bool>) -> impl IntoView {
    let offer = Memo::new(move |_| {
        setup.offer().unwrap_or(Offer {
            permissions: true,
            practice: true,
        })
    });
    let position = Memo::new(move |_| offer.get().position(step.get()).unwrap_or((0, 0)));
    view! {
        <header class="setup-header">
            <span class="brand">
                <svg width="22" height="20" viewBox="0 0 22 20" fill="none" aria-hidden="true">
                    <path d="M2 13V7M6.5 16V4M11 18V2M15.5 15V5M20 12V8" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"></path>
                </svg>
                "Seamone"
            </span>
            <PrivacyButton show_info/>
            <nav aria-label="경로"><ol class="setup-steps" aria-label="첫 실행 단계">
                {move || offer.get().steps().map(|shown| view! {
                    <li aria-current=move || (step.get() == shown).then_some("step")>{label(shown)}</li>
                }).collect_view()}
            </ol></nav>
            <div class="setup-progress" role="progressbar" aria-label="첫 실행 진행" aria-valuemin="1"
                aria-valuemax=move || position.get().1.to_string() aria-valuenow=move || position.get().0.to_string()>
                {move || {
                    let (now, total) = position.get();
                    (1..=total).map(|index| view! {
                        <span class="setup-segment" class:is-done=index < now class:is-current=index == now></span>
                    }).collect_view()
                }}
            </div>
            <span class="setup-count mono">{move || { let (now, total) = position.get(); format!("{now}/{total}") }}</span>
        </header>
    }
}

#[component]
fn SetupFooter(
    note: &'static str,
    label: &'static str,
    disabled: Signal<bool>,
    on_next: Callback<()>,
) -> impl IntoView {
    view! {
        <footer class="setup-footer">
            <p class="setup-note">{note}</p>
            <button class="primary" disabled=move || disabled.get() on:click=move |_| on_next.run(())>{label}</button>
        </footer>
    }
}

#[component]
fn SetupError(setup: Setup) -> impl IntoView {
    view! {
        <Show when=move || !setup.error.with(String::is_empty)>
            <p class="error" role="alert" aria-label="첫 실행 오류">{move || setup.error.get()}</p>
        </Show>
    }
}

#[component]
fn LanguageStep(setup: Setup, language: LanguageSetting) -> impl IntoView {
    let draft = RwSignal::new(language.suggestion());
    let busy = Signal::derive(move || {
        setup.saving.get() || language.saving.get() || language.state.get() == LoadState::Loading
    });
    view! {
        <section class="setup-step" aria-labelledby="language-step-heading">
            <h2 id="language-step-heading">"주로 어떤 언어로 말하나요?"</h2>
            <p>{format!("{}개 언어 가운데 주로 말하는 언어를 고르세요. 고른 언어로 이 컴퓨터 안에서 받아쓰고, 같은 언어로 확정한 문장만 모아 학습합니다.", LANGUAGES.len())}</p>
            <LanguagePicker selected=draft.into() system=language.system() disabled=busy
                on_pick=Callback::new(move |choice| draft.set(choice))/>
            <LanguageError setting=language/>
            <SetupError setup/>
        </section>
        <SetupFooter note="다음을 눌러야 저장되며 설정에서 바꿀 수 있습니다" label="다음" disabled=busy
            on_next=Callback::new(move |()| setup.finish_language(language, draft.get_untracked()))/>
    }
}

#[component]
fn ModelStep(setup: Setup, model: ModelSetup, on_next: Callback<()>) -> impl IntoView {
    view! {
        <section class="setup-step" aria-labelledby="model-step-heading">
            <h2 id="model-step-heading">"로컬 모델 내려받기"</h2>
            <p>"처음 모델을 받을 때만 인터넷이 필요합니다."</p>
            <ModelCard model compact=false/>
            <div class="setup-row" role="group" aria-label="정리 모델">
                <span class="setup-row-icon" aria-hidden="true">
                    <svg width="18" height="18" viewBox="0 0 18 18" fill="none">
                        <circle cx="9" cy="9" r="7" stroke="currentColor" stroke-width="1.6"></circle>
                        <path d="M9 5v4l2.5 1.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"></path>
                    </svg>
                </span>
                <div class="setup-row-text">
                    <strong>"정리 모델"</strong>
                    <p>"준비 중, 준비되기 전에는 받아쓴 그대로 넣습니다"</p>
                </div>
                <span class="setup-badge">"대기"</span>
            </div>
            <SetupError setup/>
        </section>
        <SetupFooter note="모델을 받는 동안에도 다음 단계로 넘어갈 수 있습니다" label="다음" disabled=setup.saving.into() on_next/>
    }
}

const fn access_badge(access: Access) -> &'static str {
    match access {
        Access::Granted => "허용됨",
        Access::NotAsked => "처음 녹음할 때 묻습니다",
        Access::Denied => "아직 허용되지 않음",
        Access::Unsupported => "",
    }
}

#[component]
fn PermissionRows(setup: Setup) -> impl IntoView {
    setup.watch_permissions();
    let microphone = Signal::derive(move || {
        setup
            .permissions()
            .map_or(Access::Unsupported, |permissions| permissions.microphone)
    });
    let accessibility = Signal::derive(move || {
        setup
            .permissions()
            .map_or(Access::Unsupported, |permissions| permissions.accessibility)
    });
    view! {
        <PermissionRow setup permission=Permission::Microphone access=microphone/>
        <PermissionRow setup permission=Permission::Accessibility access=accessibility/>
        <Show when=move || !setup.permission_error.with(String::is_empty)>
            <p class="error" role="alert">{move || setup.permission_error.get()}</p>
        </Show>
        <SetupError setup/>
    }
}

#[component]
fn PermissionStep(setup: Setup, on_next: Callback<()>) -> impl IntoView {
    view! {
        <section class="setup-step" aria-labelledby="permission-step-heading">
            <h2 id="permission-step-heading">"macOS 권한 설정"</h2>
            <p>"받아쓰기와 다른 앱 입력칸 자동 입력을 위해 아래 권한이 필요합니다. 시스템 설정에서 켜면 이 화면이 저절로 바뀝니다."</p>
            <PermissionRows setup/>
        </section>
        <SetupFooter note="지금은 건너뛰고 보관함 설정에서 다시 확인할 수 있습니다" label="다음" disabled=setup.saving.into() on_next/>
    }
}

#[component]
fn PermissionRow(setup: Setup, permission: Permission, access: Signal<Access>) -> impl IntoView {
    let (title, purpose) = match permission {
        Permission::Microphone => (
            "마이크 권한",
            "음성을 이 컴퓨터 안에서 바로 듣기 위해 필요합니다",
        ),
        Permission::Accessibility => (
            "손쉬운 사용 권한",
            "다른 앱의 입력칸에 글을 넣으려면 필요합니다, 없으면 복사 팝업으로만 받습니다",
        ),
    };
    let icon = move || {
        match permission {
        Permission::Microphone => view! {
            <svg width="18" height="18" viewBox="0 0 18 18" fill="none">
                <rect x="6" y="1.5" width="6" height="10" rx="3" fill="currentColor"></rect>
                <path d="M3.5 8.5a5.5 5.5 0 0 0 11 0M9 14v2.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"></path>
            </svg>
        }.into_any(),
        Permission::Accessibility => view! {
            <svg width="18" height="18" viewBox="0 0 18 18" fill="none">
                <circle cx="9" cy="3" r="1.8" fill="currentColor"></circle>
                <path d="M3 6.5h12M9 6.5v4.5M9 11l-2.5 5M9 11l2.5 5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"></path>
            </svg>
        }.into_any(),
    }
    };
    view! {
        <Show when=move || access.get() != Access::Unsupported>
            <div class="setup-row" role="group" aria-label=title>
                <span class="setup-row-icon" class:is-granted=move || access.get() == Access::Granted aria-hidden="true">{icon()}</span>
                <div class="setup-row-text">
                    <strong>{title}
                        <span class="setup-badge" class:is-granted=move || access.get() == Access::Granted>{move || access_badge(access.get())}</span>
                    </strong>
                    <p>{purpose}</p>
                </div>
                <Show when=move || access.get() == Access::Denied>
                    <button type="button" on:click=move |_| setup.open_settings(permission)>"시스템 설정 열기"</button>
                </Show>
            </div>
        </Show>
    }
}

#[component]
fn ShortcutCard(title: &'static str, keys: &'static str, text: &'static str) -> impl IntoView {
    view! {
        <div class="shortcut-card" role="group" aria-label=title>
            <strong>{title}</strong>
            <kbd class="shortcut-keys">{keys}</kbd>
            <p>{text}</p>
        </div>
    }
}

#[component]
fn ShortcutCards() -> impl IntoView {
    let keys = Shortcuts::here();
    view! {
            <div class="shortcut-cards">
                <ShortcutCard title="받아쓰기" keys=keys.dictate text="한 번 눌러 켜고 다시 눌러 끝, 누른 채 말하면 뗄 때 끝, Esc 취소"/>
                <ShortcutCard title="마지막 받아쓰기 붙여넣기" keys=keys.paste_last text="직접 넣지 못한 경우에도 마지막으로 받아쓴 글을 바로 붙여 넣습니다"/>
            </div>
    }
}

#[component]
pub fn KeyboardSettings(setup: Setup, microphone: Microphone) -> impl IntoView {
    view! {
        <Show when=move || matches!(microphone.supported.get(), Some(Ok(true)))>
            <section class="setting-row" aria-labelledby="keyboard-settings-heading">
                <h3 id="keyboard-settings-heading">"받아쓰기 단축키와 권한"</h3>
                <ShortcutCards/>
                <InputOptions/>
                <Show when=move || setup.permissions().is_none_or(Permissions::needs_step)>
                    <PermissionRows setup/>
                </Show>
            </section>
        </Show>
    }
}

#[component]
fn InputOptions() -> impl IntoView {
    let options = RwSignal::new(None::<Options>);
    let pending = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let change = move |next: Option<Options>| {
        if pending.get_untracked() {
            return;
        }
        pending.set(true);
        error.set(String::new());
        spawn_local(async move {
            let result = match next {
                None => api::call_typed::<command::GetDictationOptions>(EmptyArgs {}).await,
                Some(next) => api::call_typed::<command::SetDictationOptions>(next)
                    .await
                    .map(|()| next),
            };
            if pending.is_disposed() {
                return;
            }
            match result {
                Ok(current) => options.set(Some(current)),
                Err(message) => error.set(message),
            }
            pending.set(false);
        });
    };
    change(None);
    let toggle = move |edits: bool| {
        if let Some(mut current) = options.get_untracked() {
            if edits {
                current.collect_edits = !current.collect_edits;
            } else {
                current.verbatim = !current.verbatim;
            }
            change(Some(current));
        }
    };
    view! {
        <section class="input-options" aria-label="입력 동작">
            <h3>"입력 동작"</h3>
            <button role="switch" aria-label="받아쓴 그대로 넣기"
                aria-checked=move || options.get().is_some_and(|o| o.verbatim).to_string()
                disabled=move || pending.get() || options.get().is_none() on:click=move |_| toggle(false)>
                <span>"받아쓴 그대로 넣기"<small>"말버릇과 문장 부호를 정리하지 않습니다"</small></span>
            </button>
            <button role="switch" aria-label="입력칸에서 고친 글을 라벨 초안으로 가져오기"
                aria-checked=move || options.get().is_some_and(|o| o.collect_edits).to_string()
                disabled=move || pending.get() || options.get().is_none() on:click=move |_| toggle(true)>
                <span>"입력칸에서 고친 글을 라벨 초안으로 가져오기"
                    <small>"macOS에서 받아쓴 부분의 수정 내용을 이 기기에 저장합니다. 입력칸을 벗어나면 읽기를 멈춥니다. 직접 확정해야 학습에 쓰입니다."</small>
                </span>
            </button>
            <Show when=move || !error.with(String::is_empty)>
                <p role="alert" class="error">{move || error.get()}</p>
                <Show when=move || options.get().is_none()>
                    <button on:click=move |_| change(None)>"설정 다시 읽기"</button>
                </Show>
            </Show>
        </section>
    }
}

#[component]
fn PracticeStep(setup: Setup, on_next: Callback<()>) -> impl IntoView {
    let keys = Shortcuts::here();
    let typed = RwSignal::new(false);
    view! {
        <section class="setup-step" aria-labelledby="practice-step-heading">
            <h2 id="practice-step-heading">"단축키와 연습"</h2>
            <p>"연습 칸에 커서를 두고 받아쓰기 단축키를 눌러 보세요."</p>
            <ShortcutCards/>
            <label class="practice-label" for="practice-field">"연습 칸"</label>
            <textarea class="practice-field" id="practice-field"
                placeholder=format!("여기에 커서를 두고 {} 를 누른 뒤 말해 보세요", keys.dictate)
                on:input=move |event| typed.set(!event_target_value(&event).trim().is_empty())></textarea>
            <Show when=move || typed.get()>
                <p class="practice-done" role="status">"연습 칸에 글이 입력되었습니다"</p>
            </Show>
            <SetupError setup/>
        </section>
        <SetupFooter note="연습으로 받아쓴 글도 보관함에 녹음으로 남습니다" label="시작하기" disabled=setup.saving.into() on_next/>
    }
}

#[cfg(test)]
mod tests {
    use super::{Device, Setup, access_badge};
    use leptos::prelude::*;
    use seamone_core::{
        permission::{Access, Permissions},
        setup::Offer,
    };

    const MAC: Permissions = Permissions {
        microphone: Access::Granted,
        accessibility: Access::Denied,
    };

    #[test]
    fn a_desktop_that_answered_stays_a_desktop_when_a_later_read_fails() {
        assert_eq!(Device::Unknown.offer(), None);
        let desktop = Device::Desktop(MAC);
        crate::test_view::owner().with(|| {
            let setup = Setup::new();
            setup.receive_permissions(Err("조회 실패".into()));
            assert_eq!(setup.device.get_untracked(), Device::Unknown);
            setup.receive_permissions(Ok(MAC));
            setup.receive_permissions(Err("재조회 실패".into()));
            assert_eq!(setup.device.get_untracked(), desktop);
            assert!(
                setup
                    .permission_error
                    .get_untracked()
                    .contains("재조회 실패")
            );
            setup.receive_permissions(Ok(MAC));
            assert_eq!(setup.permission_error.get_untracked(), "");
        });
        assert_eq!(
            desktop.offer(),
            Some(Offer {
                permissions: true,
                practice: true
            })
        );
        assert_eq!(
            Device::Other.offer(),
            Some(Offer {
                permissions: false,
                practice: false
            })
        );
        let linux = Permissions {
            microphone: Access::Unsupported,
            accessibility: Access::Unsupported,
        };
        assert_eq!(
            Device::Desktop(linux).offer(),
            Some(Offer {
                permissions: false,
                practice: true
            })
        );
    }

    #[test]
    fn only_unsupported_permissions_have_no_badge() {
        for access in [Access::Granted, Access::NotAsked, Access::Denied] {
            assert!(!access_badge(access).is_empty(), "{access:?}");
        }
        assert_eq!(access_badge(Access::Unsupported), "");
    }
}
