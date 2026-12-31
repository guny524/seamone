//! 첫 자동 정리에서 달라진 구간만 표시한다. 사용자가 나중에 고친 라벨은 이 비교에 쓰지 않는다.
use leptos::prelude::*;
use seamone_core::dictation::Transcript;
use unicode_segmentation::UnicodeSegmentation;

const MAX_CELLS: usize = 512 * 512;

#[derive(Debug, Default, PartialEq, Eq)]
struct Change {
    removed: String,
    added: String,
}

fn compare(before: &[&str], after: &[&str]) -> Option<Vec<Change>> {
    let columns = after.len() + 1;
    let cells = (before.len() + 1).checked_mul(columns)?;
    if cells > MAX_CELLS {
        return None;
    }
    let mut common = vec![0_u16; cells];
    for i in (0..before.len()).rev() {
        for j in (0..after.len()).rev() {
            let index = i * columns + j;
            common[index] = if before[i] == after[j] {
                common[index + columns + 1] + 1
            } else {
                common[index + columns].max(common[index + 1])
            };
        }
    }

    let mut result = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < before.len() || j < after.len() {
        if before.get(i) == after.get(j) {
            i += 1;
            j += 1;
            continue;
        }
        let mut change = Change::default();
        while before.get(i) != after.get(j) {
            let index = i * columns + j;
            if j == after.len() || i < before.len() && common[index + columns] >= common[index + 1]
            {
                change.removed.push_str(before[i]);
                i += 1;
            } else {
                change.added.push_str(after[j]);
                j += 1;
            }
        }
        result.push(change);
    }
    Some(result)
}

fn differences(raw: &str, cleaned: &str) -> Option<Vec<Change>> {
    if raw == cleaned {
        return None;
    }
    if raw.len().max(cleaned.len()) > seamone_core::review::MAX_TEXT_BYTES {
        return None;
    }
    compare(
        &raw.graphemes(true).collect::<Vec<_>>(),
        &cleaned.graphemes(true).collect::<Vec<_>>(),
    )
    .or_else(|| {
        compare(
            &raw.split_word_bounds().collect::<Vec<_>>(),
            &cleaned.split_word_bounds().collect::<Vec<_>>(),
        )
    })
}

pub(super) fn changes(text: &Transcript) -> Option<impl IntoView + use<>> {
    let changes = differences(&text.raw, text.cleaned.as_deref()?)?;
    Some(view! {
        <section class="cleanup-changes" aria-label="자동 정리에서 달라진 부분">
            <h3>"자동 정리에서 달라진 부분"</h3>
            <p>{changes.into_iter().map(|Change {removed, added}| view! {
                <span>
                    {(!removed.is_empty()).then(||view!{<del title="지운 글">{removed}</del>})}
                    {(!added.is_empty()).then(||view!{<ins title="더한 글">{added}</ins>})}
                </span>
            }).collect_view()}</p>
        </section>
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_follow_the_original_and_preserve_combining_characters() {
        let changes = differences("어 내일 세 시 아니 네 시", "내일 네 시.").unwrap();
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].removed, "어 ");
        assert_eq!(changes[1].removed, "세 시 아니 ");
        assert_eq!(changes[2].added, ".");
        let replaced = differences("a\u{301}👍🏽", "a👍🏻").unwrap();
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].removed, "a\u{301}👍🏽");
        assert_eq!(replaced[0].added, "a👍🏻");
        assert!(differences("네", "네").is_none());
    }

    #[test]
    fn long_comparisons_use_word_boundaries_and_bound_the_matrix_size() {
        let text = "회의에서는 ".repeat(120);
        let changes = differences(&text, &format!("{text}확인")).unwrap();
        assert_eq!(changes[0].added, "확인");
        let text = "회의에서는 ".repeat(5_000);
        assert!(differences(&text, &format!("{text}확인")).is_none());
    }
}
