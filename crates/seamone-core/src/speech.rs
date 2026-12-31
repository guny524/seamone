//! 받아쓰기 언어, 녹음마다 언어가 하나이고 학습 묶음은 같은 언어의 예제로만 만든다.
use alloc::string::String;
use core::fmt;
use serde::{Deserialize, Serialize};

const AUTO: &str = "auto";

/// 받아쓰기 엔진(Whisper small)이 받는 언어 하나, 코드와 그 언어로 쓴 이름과 한국어 이름이다.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KnownLanguage {
    code: &'static str,
    name: &'static str,
    korean: &'static str,
}

impl KnownLanguage {
    const fn new(code: &'static str, name: &'static str, korean: &'static str) -> Self {
        Self { code, name, korean }
    }

    /// Whisper 에 넘기는 언어 코드(예: `ko`, `haw`)
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// 그 언어로 쓴 이름(예: `日本語`)
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// 한국어 이름(예: `일본어`)
    #[must_use]
    pub const fn korean(&self) -> &'static str {
        self.korean
    }

    /// 이 항목의 받아쓰기 언어, `KnownLanguage` 는 `LANGUAGES` 밖에서 만들 수 없어 늘 받아쓸 수 있다.
    #[must_use]
    pub const fn language(&'static self) -> Language {
        Language(self)
    }
}

/// Whisper small 이 받는 언어 전부, Whisper 의 언어 번호 순서다.
///
/// whisper.cpp 의 표에는 `yue`(광둥어)도 있지만 small 모델의 어휘에는 그 언어 token 이 없어 넣지 않는다.
pub static LANGUAGES: &[KnownLanguage] = &[
    KnownLanguage::new("en", "English", "영어"),
    KnownLanguage::new("zh", "中文", "중국어"),
    KnownLanguage::new("de", "Deutsch", "독일어"),
    KnownLanguage::new("es", "Español", "스페인어"),
    KnownLanguage::new("ru", "Русский", "러시아어"),
    KnownLanguage::new("ko", "한국어", "한국어"),
    KnownLanguage::new("fr", "Français", "프랑스어"),
    KnownLanguage::new("ja", "日本語", "일본어"),
    KnownLanguage::new("pt", "Português", "포르투갈어"),
    KnownLanguage::new("tr", "Türkçe", "튀르키예어"),
    KnownLanguage::new("pl", "Polski", "폴란드어"),
    KnownLanguage::new("ca", "Català", "카탈루냐어"),
    KnownLanguage::new("nl", "Nederlands", "네덜란드어"),
    KnownLanguage::new("ar", "العربية", "아랍어"),
    KnownLanguage::new("sv", "Svenska", "스웨덴어"),
    KnownLanguage::new("it", "Italiano", "이탈리아어"),
    KnownLanguage::new("id", "Bahasa Indonesia", "인도네시아어"),
    KnownLanguage::new("hi", "हिन्दी", "힌디어"),
    KnownLanguage::new("fi", "Suomi", "핀란드어"),
    KnownLanguage::new("vi", "Tiếng Việt", "베트남어"),
    KnownLanguage::new("he", "עברית", "히브리어"),
    KnownLanguage::new("uk", "Українська", "우크라이나어"),
    KnownLanguage::new("el", "Ελληνικά", "그리스어"),
    KnownLanguage::new("ms", "Bahasa Melayu", "말레이어"),
    KnownLanguage::new("cs", "Čeština", "체코어"),
    KnownLanguage::new("ro", "Română", "루마니아어"),
    KnownLanguage::new("da", "Dansk", "덴마크어"),
    KnownLanguage::new("hu", "Magyar", "헝가리어"),
    KnownLanguage::new("ta", "தமிழ்", "타밀어"),
    KnownLanguage::new("no", "Norsk", "노르웨이어"),
    KnownLanguage::new("th", "ไทย", "태국어"),
    KnownLanguage::new("ur", "اردو", "우르두어"),
    KnownLanguage::new("hr", "Hrvatski", "크로아티아어"),
    KnownLanguage::new("bg", "Български", "불가리아어"),
    KnownLanguage::new("lt", "Lietuvių", "리투아니아어"),
    KnownLanguage::new("la", "Latina", "라틴어"),
    KnownLanguage::new("mi", "Māori", "마오리어"),
    KnownLanguage::new("ml", "മലയാളം", "말라얄람어"),
    KnownLanguage::new("cy", "Cymraeg", "웨일스어"),
    KnownLanguage::new("sk", "Slovenčina", "슬로바키아어"),
    KnownLanguage::new("te", "తెలుగు", "텔루구어"),
    KnownLanguage::new("fa", "فارسی", "페르시아어"),
    KnownLanguage::new("lv", "Latviešu", "라트비아어"),
    KnownLanguage::new("bn", "বাংলা", "벵골어"),
    KnownLanguage::new("sr", "Српски", "세르비아어"),
    KnownLanguage::new("az", "Azərbaycanca", "아제르바이잔어"),
    KnownLanguage::new("sl", "Slovenščina", "슬로베니아어"),
    KnownLanguage::new("kn", "ಕನ್ನಡ", "칸나다어"),
    KnownLanguage::new("et", "Eesti", "에스토니아어"),
    KnownLanguage::new("mk", "Македонски", "마케도니아어"),
    KnownLanguage::new("br", "Brezhoneg", "브르타뉴어"),
    KnownLanguage::new("eu", "Euskara", "바스크어"),
    KnownLanguage::new("is", "Íslenska", "아이슬란드어"),
    KnownLanguage::new("hy", "Հայերեն", "아르메니아어"),
    KnownLanguage::new("ne", "नेपाली", "네팔어"),
    KnownLanguage::new("mn", "Монгол", "몽골어"),
    KnownLanguage::new("bs", "Bosanski", "보스니아어"),
    KnownLanguage::new("kk", "Қазақша", "카자흐어"),
    KnownLanguage::new("sq", "Shqip", "알바니아어"),
    KnownLanguage::new("sw", "Kiswahili", "스와힐리어"),
    KnownLanguage::new("gl", "Galego", "갈리시아어"),
    KnownLanguage::new("mr", "मराठी", "마라티어"),
    KnownLanguage::new("pa", "ਪੰਜਾਬੀ", "펀자브어"),
    KnownLanguage::new("si", "සිංහල", "싱할라어"),
    KnownLanguage::new("km", "ខ្មែរ", "크메르어"),
    KnownLanguage::new("sn", "ChiShona", "쇼나어"),
    KnownLanguage::new("yo", "Yorùbá", "요루바어"),
    KnownLanguage::new("so", "Soomaali", "소말리어"),
    KnownLanguage::new("af", "Afrikaans", "아프리칸스어"),
    KnownLanguage::new("oc", "Occitan", "오크어"),
    KnownLanguage::new("ka", "ქართული", "조지아어"),
    KnownLanguage::new("be", "Беларуская", "벨라루스어"),
    KnownLanguage::new("tg", "Тоҷикӣ", "타지크어"),
    KnownLanguage::new("sd", "سنڌي", "신드어"),
    KnownLanguage::new("gu", "ગુજરાતી", "구자라트어"),
    KnownLanguage::new("am", "አማርኛ", "암하라어"),
    KnownLanguage::new("yi", "ייִדיש", "이디시어"),
    KnownLanguage::new("lo", "ລາວ", "라오어"),
    KnownLanguage::new("uz", "Oʻzbekcha", "우즈베크어"),
    KnownLanguage::new("fo", "Føroyskt", "페로어"),
    KnownLanguage::new("ht", "Kreyòl ayisyen", "아이티 크레올어"),
    KnownLanguage::new("ps", "پښتو", "파슈토어"),
    KnownLanguage::new("tk", "Türkmençe", "투르크멘어"),
    KnownLanguage::new("nn", "Nynorsk", "노르웨이어(뉘노르스크)"),
    KnownLanguage::new("mt", "Malti", "몰타어"),
    KnownLanguage::new("sa", "संस्कृतम्", "산스크리트어"),
    KnownLanguage::new("lb", "Lëtzebuergesch", "룩셈부르크어"),
    KnownLanguage::new("my", "မြန်မာ", "미얀마어"),
    KnownLanguage::new("bo", "བོད་ཡིག", "티베트어"),
    KnownLanguage::new("tl", "Tagalog", "타갈로그어"),
    KnownLanguage::new("mg", "Malagasy", "말라가시어"),
    KnownLanguage::new("as", "অসমীয়া", "아삼어"),
    KnownLanguage::new("tt", "Татарча", "타타르어"),
    KnownLanguage::new("haw", "ʻŌlelo Hawaiʻi", "하와이어"),
    KnownLanguage::new("ln", "Lingála", "링갈라어"),
    KnownLanguage::new("ha", "Hausa", "하우사어"),
    KnownLanguage::new("ba", "Башҡортса", "바시키르어"),
    KnownLanguage::new("jw", "Basa Jawa", "자바어"),
    KnownLanguage::new("su", "Basa Sunda", "순다어"),
];

/// 받아쓰기 언어, `LANGUAGES` 의 한 항목만 될 수 있다.
///
/// ```
/// use seamone_core::speech::Language;
/// assert_eq!(Language::parse("ja").map(|language| language.known().korean()), Ok("일본어"));
/// assert!(Language::parse("auto").is_err());
/// assert!(Language::parse("KO").is_err());
/// assert!(Language::parse("xx").is_err());
/// assert!(Language::parse("yue").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Language(&'static KnownLanguage);

impl Language {
    /// 언어 코드로 `LANGUAGES` 의 항목을 찾는다.
    /// # Errors
    /// `LANGUAGES` 에 없는 코드면 `InvalidLanguage` 를 돌려준다.
    pub fn parse(code: &str) -> Result<Self, InvalidLanguage> {
        LANGUAGES
            .iter()
            .find(|known| known.code == code)
            .map(Self)
            .ok_or(InvalidLanguage)
    }

    #[must_use]
    pub fn code(&self) -> &'static str {
        self.0.code
    }

    /// 이 언어의 이름들
    #[must_use]
    pub fn known(&self) -> &'static KnownLanguage {
        self.0
    }
}

impl TryFrom<String> for Language {
    type Error = InvalidLanguage;

    fn try_from(code: String) -> Result<Self, Self::Error> {
        Self::parse(&code)
    }
}

impl From<Language> for String {
    fn from(language: Language) -> Self {
        language.code().into()
    }
}

/// 사용자가 고른 받아쓰기 언어, 자동이면 녹음마다 말소리가 있는 첫 구간으로 언어를 한 번 감지한다.
///
/// 아직 고르지 않은 보관함은 `Option::None` 으로 나타내고, 받아쓸 때는 자동으로 본다.
///
/// ```
/// use seamone_core::speech::LanguageChoice;
/// let fixed = LanguageChoice::from_setting("ar").unwrap();
/// assert_eq!(fixed.setting_value(), "ar");
/// assert_eq!(LanguageChoice::from_setting(LanguageChoice::Auto.setting_value()), Ok(LanguageChoice::Auto));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "language", rename_all = "camelCase")]
pub enum LanguageChoice {
    Auto,
    Fixed(Language),
}

impl LanguageChoice {
    /// 보관함 설정에서 이 값을 담는 열쇠
    pub const SETTING_KEY: &'static str = "language";

    /// 보관함에 저장된 설정 값을 읽는다.
    /// # Errors
    /// 값이 `auto` 도 아니고 `LANGUAGES` 의 언어 코드도 아니면 `InvalidLanguage` 를 돌려준다.
    pub fn from_setting(value: &str) -> Result<Self, InvalidLanguage> {
        if value == AUTO {
            Ok(Self::Auto)
        } else {
            Language::parse(value).map(Self::Fixed)
        }
    }

    /// 보관함 설정에 저장할 값, 자동은 `auto` 이고 고정은 언어 코드다.
    #[must_use]
    pub fn setting_value(&self) -> &str {
        match self {
            Self::Auto => AUTO,
            Self::Fixed(language) => language.code(),
        }
    }
}

/// 언어 코드가 Seamone 이 받아쓰는 언어(`LANGUAGES`)에 없다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLanguage;

impl fmt::Display for InvalidLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("받아쓸 수 있는 언어 코드가 아닙니다. 설정에서 목록의 언어를 고르세요.")
    }
}

impl core::error::Error for InvalidLanguage {}

#[cfg(test)]
mod tests {
    use super::{KnownLanguage, LANGUAGES, Language, LanguageChoice};
    use alloc::collections::BTreeSet;

    #[test]
    fn language_round_trips_as_a_plain_json_string_and_rejects_unknown_codes() {
        let language = Language::parse("haw").unwrap();
        assert_eq!(serde_json::to_string(&language).unwrap(), "\"haw\"");
        assert_eq!(
            serde_json::from_str::<Language>("\"ko\"").unwrap().code(),
            "ko"
        );
        for code in ["", "k", "kore", "Ko", "k1", "auto", "xx", "yue"] {
            assert!(
                serde_json::from_str::<Language>(&format!("\"{code}\"")).is_err(),
                "{code}"
            );
        }
    }

    #[test]
    fn every_listed_language_parses_once_with_both_names() {
        let codes: BTreeSet<_> = LANGUAGES.iter().map(KnownLanguage::code).collect();
        assert_eq!(codes.len(), 99);
        for known in LANGUAGES {
            assert_eq!(Language::parse(known.code()).unwrap().known(), known);
            assert!(!known.name().is_empty() && !known.korean().is_empty());
        }
    }

    #[test]
    fn choice_serializes_for_ipc_and_round_trips_through_the_setting_value() {
        let fixed = LanguageChoice::Fixed(Language::parse("ja").unwrap());
        assert_eq!(
            serde_json::to_value(&fixed).unwrap(),
            serde_json::json!({"kind":"fixed","language":"ja"})
        );
        assert_eq!(
            serde_json::to_value(LanguageChoice::Auto).unwrap(),
            serde_json::json!({"kind":"auto"})
        );
        for choice in [LanguageChoice::Auto, fixed] {
            assert_eq!(
                LanguageChoice::from_setting(choice.setting_value()),
                Ok(choice)
            );
        }
        assert!(LanguageChoice::from_setting("korean").is_err());
    }
}
