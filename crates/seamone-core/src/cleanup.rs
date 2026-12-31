//! 받아쓴 원문을 기기 안 LLM 이 정리한 글(정리본)을 입력칸에 넣어도 되는지 가린다, 걸리면 원문을 넣는다.
//!
//! 정리는 말버릇과 되풀이와 말하다 고친 앞말을 지우고 문장 부호와 띄어쓰기와 줄을 고치기만 한다, 그래서 정리본에는 원문에 없던
//! 글자나 문자 체계가 거의 나오지 않는다, 받아쓴 글이 명령이나 질문이어서 LLM 이 실행하거나 답하거나 번역하면 이 검사에 걸린다.
use alloc::collections::BTreeMap;

/// 입력할 글을 고른 결과다. 정리본을 채택한 경우에만 원문과 다른 글을 넣는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Cleaned,
    Verbatim,
    Unavailable,
    Failed,
    Truncated,
    Rejected,
    TimedOut,
    Empty,
}

/// 정리본을 넣지 않고 원문을 넣는 까닭
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// 원문에 글이 있는데 정리본에 글자가 없다
    Empty,
    /// 원문에 없던 문자 체계(한글, 가나, 한자, 라틴 문자 등)가 나왔다, 번역했거나 다른 언어로 답한 것이다
    NewScript,
    /// 원문에 없던 글자가 정리본 글자의 [`ADDED_PERCENT`] 를 넘는다, 명령을 실행했거나 질문에 답한 것이다
    AddedContent,
}

/// 원문에 없던 글자가 정리본 글자 가운데 이 백분율을 넘으면 거절한다, 짧은 글에서는 [`ADDED_ALLOWANCE`] 글자까지 둔다.
pub const ADDED_PERCENT: usize = 10;

/// 정리본이 짧을 때도 원문에 없던 글자를 이만큼은 둔다(`4pm` 을 `4 p.m.` 으로 고치는 것 같은 표기 정리).
pub const ADDED_ALLOWANCE: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Script {
    Hangul,
    Kana,
    Han,
    Latin,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Thai,
    Devanagari,
    Other,
}

fn script(c: char) -> Option<Script> {
    if !c.is_alphabetic() {
        return None;
    }
    let script = match u32::from(c) {
        0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0x3130..=0x318F => Script::Hangul,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Script::Kana,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FFFF => Script::Han,
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => Script::Latin,
        0x400..=0x4FF => Script::Cyrillic,
        0x370..=0x3FF => Script::Greek,
        0x600..=0x6FF | 0x750..=0x77F => Script::Arabic,
        0x590..=0x5FF => Script::Hebrew,
        0xE00..=0xE7F => Script::Thai,
        0x900..=0x97F => Script::Devanagari,
        _ => Script::Other,
    };
    Some(script)
}

fn letters(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
}

/// 정리본을 넣어도 되면 `Ok`, 아니면 원문을 넣을 까닭을 돌려준다.
///
/// # Errors
///
/// 원문에 글자가 있는데 정리본에 없으면 [`Rejection::Empty`], 원문에 없던 문자 체계가 나오면 [`Rejection::NewScript`],
/// 원문에 없던 글자가 많으면 [`Rejection::AddedContent`] 를 돌려준다.
pub fn check(raw: &str, cleaned: &str) -> Result<(), Rejection> {
    let mut available: BTreeMap<char, usize> = BTreeMap::new();
    let mut raw_scripts = [false; 11];
    for c in letters(raw) {
        *available.entry(c).or_default() += 1;
        if let Some(script) = script(c) {
            raw_scripts[script as usize] = true;
        }
    }
    let (mut total, mut added) = (0usize, 0usize);
    for c in letters(cleaned) {
        total += 1;
        if script(c).is_some_and(|script| !raw_scripts[script as usize]) {
            return Err(Rejection::NewScript);
        }
        match available.get_mut(&c) {
            Some(count) if *count > 0 => *count -= 1,
            _ => added += 1,
        }
    }
    if total == 0 && !available.is_empty() {
        return Err(Rejection::Empty);
    }
    if added > ADDED_ALLOWANCE.max(total * ADDED_PERCENT / 100) {
        return Err(Rejection::AddedContent);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Rejection, check};

    #[test]
    fn removing_fillers_and_the_corrected_words_keeps_the_cleaned_text() {
        assert_eq!(
            check(
                "어 그러니까 음 내일 3시 아니 4시에 보자",
                "내일 4시에 보자."
            ),
            Ok(())
        );
        assert_eq!(
            check(
                "um so I think we should uh meet at 3 no 4pm",
                "I think we should meet at 4 p.m."
            ),
            Ok(())
        );
        assert_eq!(
            check("明日えーと会議は三時です", "明日、会議は三時です。"),
            Ok(())
        );
        assert_eq!(
            check(
                "우유 그리고 계란 그리고 빵 사야 돼",
                "- 우유\n- 계란\n- 빵\n사야 돼."
            ),
            Ok(())
        );
        assert_eq!(
            check(
                "이번 PR 은 어 내일 머지할게요",
                "이번 PR은 내일 머지할게요."
            ),
            Ok(())
        );
        assert_eq!(check("", ""), Ok(()));
    }

    #[test]
    fn answering_executing_or_translating_the_dictated_text_inserts_the_raw_text() {
        assert_eq!(
            check("내일 날씨 알려 줘", "내일 날씨는 맑겠습니다."),
            Err(Rejection::AddedContent)
        );
        assert_eq!(
            check("tell me the weather tomorrow", "Tomorrow will be sunny."),
            Err(Rejection::AddedContent)
        );
        assert_eq!(
            check("이거 영어로 번역해 줘", "Translate this into English."),
            Err(Rejection::NewScript)
        );
        assert_eq!(
            check("明日の会議は三時です", "내일 회의는 세 시입니다."),
            Err(Rejection::NewScript)
        );
        assert_eq!(check("어 음", ""), Err(Rejection::Empty));
    }

    #[test]
    fn a_few_new_letters_are_allowed_only_up_to_the_allowance() {
        assert_eq!(check("meet at 4pm", "Meet at 4 p.m."), Ok(()));
        assert_eq!(check("네", "네, 알겠습니다."), Err(Rejection::AddedContent));
    }
}
