//! 받아쓰기 언어 고르기, 첫 실행의 언어 단계(`crate::setup`)와 설정의 언어 줄이 같은 고르기 부품을 쓴다.
use crate::api;
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    ipc::{EmptyArgs, SetLanguageArgs, command},
    speech::{KnownLanguage, LANGUAGES, Language, LanguageChoice},
};

const FEATURED: [&str; 8] = ["ko", "en", "ja", "zh", "es", "de", "fr", "ar"];

/// 브라우저가 알려 준 언어 태그(예: `ko-KR`, `nb-NO`)를 받아쓰기 언어로 바꾼다, 목록에 없으면 `None` 이다.
pub fn from_locale(tag: &str) -> Option<Language> {
    let primary = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    let code = match primary.as_str() {
        "nb" => "no",
        "jv" => "jw",
        "iw" => "he",
        "in" => "id",
        "fil" => "tl",
        "ji" => "yi",
        other => other,
    };
    Language::parse(code).ok()
}

/// 웹뷰가 `navigator.language` 로 알려 준 언어, macOS `WKWebView` 가 이 값을 운영체제 언어로 주는지는 사람 시험에서 확인한다.
pub fn system_language() -> Option<Language> {
    web_sys::window()?
        .navigator()
        .language()
        .as_deref()
        .and_then(from_locale)
}

fn matches(known: &KnownLanguage, query: &str) -> bool {
    known.code() == query
        || known.name().to_lowercase().contains(query)
        || known.korean().contains(query)
}

/// 고르기 목록에 보일 언어, 검색어가 없으면 99개를 모두 보이되 이 컴퓨터의 언어, 자주 쓰는 언어, 나머지 순서로 놓는다.
pub fn shown(query: &str, system: Option<&'static KnownLanguage>) -> Vec<Language> {
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        return LANGUAGES
            .iter()
            .filter(|known| matches(known, &query))
            .map(KnownLanguage::language)
            .collect();
    }
    let mut list: Vec<_> = FEATURED
        .iter()
        .filter_map(|code| Language::parse(code).ok())
        .collect();
    if let Some(system) = system {
        list.retain(|language| language.known() != system);
        list.insert(0, system.language());
    }
    for known in LANGUAGES {
        if !list.iter().any(|language| language.known() == known) {
            list.push(known.language());
        }
    }
    list
}

/// 언어 이름, 그 언어로 쓴 이름과 한국어 이름이 다르면 둘 다 보인다(예: `日本語 (일본어)`).
pub fn language_name(language: &Language) -> String {
    let known = language.known();
    if known.name() == known.korean() {
        known.name().to_owned()
    } else {
        format!("{} ({})", known.name(), known.korean())
    }
}

/// 설정에 보일 지금 언어
pub fn choice_label(choice: Option<&LanguageChoice>) -> String {
    match choice {
        None => "아직 고르지 않음(자동으로 알아내기)".to_owned(),
        Some(LanguageChoice::Auto) => "자동으로 알아내기".to_owned(),
        Some(LanguageChoice::Fixed(language)) => language_name(language),
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum LoadState {
    Loading,
    Ready,
    Failed(String),
}

/// 보관함에 저장된 받아쓰기 언어, `choice` 가 `None` 이면 아직 고르지 않았고 그동안 받아쓰기는 자동으로 감지한다.
#[derive(Clone, Copy)]
pub struct LanguageSetting {
    pub choice: RwSignal<Option<LanguageChoice>>,
    pub state: RwSignal<LoadState>,
    pub saving: RwSignal<bool>,
    pub error: RwSignal<String>,
    system: StoredValue<Option<Language>>,
}

impl LanguageSetting {
    pub fn new(system: Option<Language>) -> Self {
        Self {
            choice: RwSignal::new(None),
            state: RwSignal::new(LoadState::Loading),
            saving: RwSignal::new(false),
            error: RwSignal::new(String::new()),
            system: StoredValue::new(system),
        }
    }

    pub fn load(self) {
        self.state.set(LoadState::Loading);
        spawn_local(async move {
            let result = api::call_typed::<command::GetLanguage>(EmptyArgs {}).await;
            self.receive(result);
        });
    }

    fn receive(self, result: Result<Option<LanguageChoice>, String>) {
        match result {
            Ok(choice) => {
                self.choice.set(choice);
                self.state.set(LoadState::Ready);
            }
            Err(error) => self.state.set(LoadState::Failed(error)),
        }
    }

    pub fn system(self) -> Option<Language> {
        self.system.get_value()
    }

    /// 처음 고를 때 미리 골라 둘 값, 이 컴퓨터의 언어가 목록에 있으면 그 언어이고 없으면 자동이다.
    pub fn suggestion(self) -> LanguageChoice {
        self.system()
            .map_or(LanguageChoice::Auto, LanguageChoice::Fixed)
    }

    /// 언어를 저장한다, 저장하면 `on_saved` 를 부르고 실패하면 앞의 설정을 그대로 두고 까닭을 보인다.
    pub fn choose(self, choice: LanguageChoice, on_saved: Option<Callback<()>>) {
        if !self.begin_save() {
            return;
        }
        spawn_local(async move {
            let result = api::call_typed::<command::SetLanguage>(SetLanguageArgs {
                choice: choice.clone(),
            })
            .await;
            if self.receive_saved(choice, result)
                && let Some(on_saved) = on_saved
            {
                on_saved.run(());
            }
        });
    }

    fn begin_save(self) -> bool {
        if self.saving.get_untracked() {
            return false;
        }
        self.saving.set(true);
        self.error.set(String::new());
        true
    }

    fn receive_saved(self, choice: LanguageChoice, result: Result<(), String>) -> bool {
        self.saving.set(false);
        match result {
            Ok(()) => {
                self.choice.set(Some(choice));
                self.state.set(LoadState::Ready);
                true
            }
            Err(error) => {
                self.error.set(format!(
                    "언어를 저장하지 못했습니다. 앞의 설정을 그대로 씁니다. {error}"
                ));
                false
            }
        }
    }
}

#[component]
pub fn LanguagePicker(
    selected: Signal<LanguageChoice>,
    system: Option<Language>,
    disabled: Signal<bool>,
    on_pick: Callback<LanguageChoice>,
) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let system = system.map(|language| language.known());
    let options = Memo::new(move |_| shown(&query.get(), system));
    view! {
        <div class="language-picker">
            <label class="language-search-wrap">
            <svg width="18" height="18" viewBox="0 0 18 18" fill="none" aria-hidden="true">
                <circle cx="7.5" cy="7.5" r="5.25" stroke="currentColor" stroke-width="1.6"></circle>
                <path d="m11.5 11.5 4 4" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"></path>
            </svg>
            <input type="search" class="language-search" aria-label="언어 검색"
                placeholder="언어 이름 검색 (예: 한국어, English, 日本語)"
                prop:value=move || query.get()
                on:input=move |event| query.set(event_target_value(&event))/>
            </label>
            <ul class="language-list">
                <For each=move || options.get() key=|language| language.code()
                    children=move |language| {
                        let code = language.code();
                        let known = language.known();
                        let name = language_name(&language);
                        let pressed = move || selected.with(|choice| matches!(choice, LanguageChoice::Fixed(chosen) if chosen.code() == code));
                        let korean = (known.name() != known.korean()).then(|| known.korean());
                        let pick = language.clone();
                        view! {
                            <li><button type="button" class="language-option" aria-label=name
                                aria-pressed=move || pressed().to_string() disabled=move || disabled.get()
                                on:click=move |_| on_pick.run(LanguageChoice::Fixed(pick.clone()))>
                                <span class="language-radio" aria-hidden="true"></span>
                                <span class="language-own" dir="auto">{known.name()}</span>
                                {(system.map(KnownLanguage::code) == Some(code)).then(|| view! {
                                    <span class="language-badge" aria-hidden="true">"이 컴퓨터의 언어"</span>
                                })}
                                <span class="language-korean" aria-hidden="true">{move || if pressed() { Some("선택됨") } else { korean }}</span>
                            </button></li>
                        }
                    }/>
            </ul>
            <p class="language-count">
                <span>{move || if query.with(|query| query.trim().is_empty()) { "스크롤하여 모든 언어 보기" } else { "찾은 언어" }}</span>
                <span class="mono">{move || options.with(Vec::len)}</span>
            </p>
            <Show when=move || options.with(Vec::is_empty)>
                <p class="input-help">"찾는 언어가 목록에 없습니다. 자동으로 알아내기를 고르세요."</p>
            </Show>
            <button type="button" class="language-auto" aria-label="자동으로 알아내기"
                aria-pressed=move || selected.with(|choice| *choice == LanguageChoice::Auto).to_string()
                disabled=move || disabled.get()
                on:click=move |_| on_pick.run(LanguageChoice::Auto)>
                <span class="language-auto-text">
                    <strong>"자동으로 알아내기"</strong>
                    <span>"녹음마다 처음 말한 부분으로 언어를 알아냅니다. 짧게 말하면 언어를 잘못 알아들을 수 있습니다."</span>
                </span>
                <span class="language-radio" aria-hidden="true"></span>
            </button>
        </div>
    }
}

#[component]
pub fn LanguageError(setting: LanguageSetting) -> impl IntoView {
    view! {
        <Show when=move || !setting.error.with(String::is_empty)>
            <p class="error" role="alert" aria-label="언어 저장 오류">{move || setting.error.get()}</p>
        </Show>
    }
}

#[component]
pub fn LanguageSettingRow(setting: LanguageSetting) -> impl IntoView {
    let open = RwSignal::new(false);
    let current = Signal::derive(move || setting.choice.get().unwrap_or(LanguageChoice::Auto));
    view! {
        <section class="setting-row" aria-labelledby="language-setting-heading">
            <h3 id="language-setting-heading">"받아쓰기 언어"</h3>
            <p>"다음 받아쓰기부터 이 언어로 받아씁니다. 이미 받아쓴 녹음의 언어는 바뀌지 않습니다."</p>
            <p class="setting-value" aria-label="지금 받아쓰기 언어">{move || choice_label(setting.choice.get().as_ref())}</p>
            <Show when=move || matches!(setting.state.get(), LoadState::Failed(_))>
                <p class="error" role="alert" aria-label="언어 설정 조회 오류">{move || match setting.state.get() {
                    LoadState::Failed(error) => format!("언어 설정을 불러오지 못했습니다. 그동안 받아쓰기는 자동으로 언어를 알아냅니다. {error}"),
                    _ => String::new(),
                }}</p>
                <button type="button" disabled=move || setting.saving.get() on:click=move |_| setting.load()>"언어 설정 다시 불러오기"</button>
            </Show>
            <button type="button" aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|shown| *shown = !*shown)>
                {move || if open.get() { "언어 목록 닫기" } else { "바꾸기" }}
            </button>
            <Show when=move || open.get()>
                <LanguagePicker selected=current system=setting.system() disabled=Signal::derive(move || setting.saving.get() || setting.state.get() == LoadState::Loading)
                    on_pick=Callback::new(move |choice| setting.choose(choice, None))/>
            </Show>
            <LanguageError setting/>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_view::owner;

    fn code(language: Option<Language>) -> Option<&'static str> {
        language.map(|language| language.code())
    }

    #[test]
    fn locale_tags_map_to_whisper_codes_and_unknown_tags_fall_back_to_none() {
        assert_eq!(code(from_locale("ko-KR")), Some("ko"));
        assert_eq!(code(from_locale("zh-Hant-TW")), Some("zh"));
        assert_eq!(code(from_locale("nb_NO")), Some("no"));
        assert_eq!(code(from_locale("jv-ID")), Some("jw"));
        assert_eq!(code(from_locale("fil")), Some("tl"));
        assert_eq!(code(from_locale("EN-us")), Some("en"));
        assert_eq!(code(from_locale("yue-HK")), None);
        assert_eq!(code(from_locale("xx")), None);
        assert_eq!(code(from_locale("")), None);
    }

    #[test]
    fn search_finds_languages_by_code_own_name_or_korean_name_and_otherwise_shows_featured() {
        let codes = |query: &str, system: Option<&'static KnownLanguage>| -> Vec<&'static str> {
            shown(query, system).iter().map(Language::code).collect()
        };
        let all = codes("", None);
        assert_eq!(all[..FEATURED.len()], FEATURED);
        assert_eq!(all.len(), LANGUAGES.len());
        let swahili = Language::parse("sw").unwrap().known();
        let with_swahili = codes(" ", Some(swahili));
        assert_eq!(with_swahili[..2], ["sw", "ko"]);
        assert_eq!(with_swahili.len(), LANGUAGES.len());
        let japanese = Language::parse("ja").unwrap().known();
        let with_japanese = codes("", Some(japanese));
        assert_eq!(with_japanese[..3], ["ja", "ko", "en"]);
        assert_eq!(with_japanese.len(), LANGUAGES.len());
        assert_eq!(codes("스와", None), ["sw"]);
        assert_eq!(codes("español", None), ["es"]);
        assert_eq!(codes("ESPAÑOL", None), ["es"]);
        assert_eq!(codes("haw", None), ["haw"]);
        assert_eq!(codes("광둥", None), Vec::<&str>::new());
    }

    #[test]
    fn names_show_both_forms_only_when_they_differ() {
        assert_eq!(language_name(&Language::parse("ko").unwrap()), "한국어");
        assert_eq!(
            language_name(&Language::parse("ja").unwrap()),
            "日本語 (일본어)"
        );
        assert_eq!(choice_label(None), "아직 고르지 않음(자동으로 알아내기)");
        assert_eq!(
            choice_label(Some(&LanguageChoice::Auto)),
            "자동으로 알아내기"
        );
    }

    #[test]
    fn first_run_suggests_the_system_language_or_automatic_detection() {
        owner().with(|| {
            let setting = LanguageSetting::new(Language::parse("ja").ok());
            assert_eq!(
                setting.suggestion(),
                LanguageChoice::Fixed(Language::parse("ja").unwrap())
            );
            assert_eq!(
                LanguageSetting::new(None).suggestion(),
                LanguageChoice::Auto
            );
        });
    }

    #[test]
    fn a_failed_save_keeps_the_previous_choice_and_one_save_runs_at_a_time() {
        owner().with(|| {
            let setting = LanguageSetting::new(None);
            let korean = LanguageChoice::Fixed(Language::parse("ko").unwrap());
            setting.receive(Ok(Some(korean.clone())));
            assert!(setting.begin_save());
            assert!(!setting.begin_save());
            assert!(!setting.receive_saved(LanguageChoice::Auto, Err("시험 저장 실패".into())));
            assert_eq!(setting.choice.get_untracked(), Some(korean));
            assert!(setting.error.get_untracked().contains("시험 저장 실패"));
            assert!(!setting.saving.get_untracked());
            assert!(setting.begin_save());
            assert_eq!(setting.error.get_untracked(), "");
            assert!(setting.receive_saved(LanguageChoice::Auto, Ok(())));
            assert_eq!(setting.choice.get_untracked(), Some(LanguageChoice::Auto));
        });
    }

    #[test]
    fn a_save_after_a_failed_load_makes_the_setting_ready() {
        owner().with(|| {
            let setting = LanguageSetting::new(None);
            setting.receive(Err("시험 조회 실패".into()));
            assert!(setting.begin_save());
            assert!(setting.receive_saved(LanguageChoice::Auto, Ok(())));
            assert!(
                setting
                    .state
                    .with_untracked(|state| *state == LoadState::Ready)
            );
        });
    }
}
