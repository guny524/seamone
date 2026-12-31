use crate::{
    language::language_name,
    workspace::{ReviewSaveState, Workspace},
};
use leptos::prelude::*;
use seamone_core::{
    ipc::DictationText,
    review::{
        LabelState, LibraryPage, RecordingInfo, RecordingKind, RecordingSummary, SAMPLE_RATE,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Unlabeled,
    Dictation,
    Recording,
}

impl Filter {
    fn includes(self, summary: Option<&RecordingSummary>) -> bool {
        match self {
            Self::All => true,
            Self::Unlabeled => summary.is_some_and(|item| {
                item.original == LabelState::Unlabeled
                    || item.cleanup == Some(LabelState::Unlabeled)
            }),
            Self::Dictation => summary.is_some_and(|item| item.kind == RecordingKind::Dictation),
            Self::Recording => summary.is_some_and(|item| item.kind == RecordingKind::Recording),
        }
    }
}

pub(crate) fn duration_label(samples: u64) -> String {
    let seconds = samples / SAMPLE_RATE;
    let tenth = samples % SAMPLE_RATE * 10 / SAMPLE_RATE;
    format!("{}:{:02}.{tenth}", seconds / 60, seconds % 60)
}

pub(crate) fn label_text(state: LabelState) -> &'static str {
    match state {
        LabelState::Unlabeled => "라벨 안 함",
        LabelState::Draft => "초안",
        LabelState::Confirmed => "확정",
    }
}

pub(crate) fn source_text(summary: &RecordingSummary) -> &str {
    match summary.kind {
        RecordingKind::Dictation => summary.target_app.as_deref().unwrap_or("받아쓰기"),
        RecordingKind::Recording => "긴 녹음",
        RecordingKind::File => "파일",
        RecordingKind::Existing => "기존 녹음",
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Row {
    info: RecordingInfo,
    summary: Option<RecordingSummary>,
    day: Option<String>,
}

fn rows(page: &LibraryPage, filter: Filter) -> Vec<Row> {
    let mut previous = None;
    page.recordings
        .iter()
        .filter_map(|info| {
            let summary = page.summaries.get(&info.id);
            if !filter.includes(summary) {
                return None;
            }
            let date = summary
                .and_then(|item| item.saved_at.as_deref())
                .and_then(|time| time.split_once(' ').map(|(day, _)| day));
            let day = (date != previous).then(|| date.unwrap_or("날짜 미상").to_owned());
            previous = date;
            Some(Row {
                info: info.clone(),
                summary: summary.cloned(),
                day,
            })
        })
        .collect()
}

#[component]
fn Filters(filter: RwSignal<Filter>) -> impl IntoView {
    let choices = [
        (Filter::All, "전체"),
        (Filter::Unlabeled, "라벨 안 함만"),
        (Filter::Dictation, "받아쓰기만"),
        (Filter::Recording, "긴 녹음만"),
    ];
    view! {
        <div class="library-filters" role="group" aria-label="보관함 필터">
            {choices.into_iter().map(|(value, label)| view! {
                <button type="button" aria-pressed=move || (filter.get() == value).to_string()
                    on:click=move |_| filter.set(value)>{label}</button>
            }).collect_view()}
        </div>
    }
}

#[component]
pub(crate) fn LabelBadge(state: LabelState) -> impl IntoView {
    view! {
        <span class="label-badge" class:is-confirmed=state == LabelState::Confirmed
            class:is-draft=state == LabelState::Draft>{label_text(state)}</span>
    }
}

#[component]
pub(crate) fn Recordings(
    workspace: StoredValue<Workspace>,
    compact: bool,
    locked: Signal<bool>,
) -> impl IntoView {
    let workspace = workspace.get_value();
    let filter = RwSignal::new(Filter::All);
    let shown = Memo::new(move |_| {
        workspace.library.with(|page| {
            page.as_ref()
                .map_or_else(Vec::new, |page| rows(page, filter.get()))
        })
    });
    let counts = move || {
        workspace.library.with(|page| {
            page.as_ref().map(|page| {
                let confirmed = page
                    .summaries
                    .values()
                    .filter(|summary| summary.cleanup == Some(LabelState::Confirmed))
                    .count();
                format!(
                    "원문 학습 대기 {}개 · 보관함의 확정 정리본 {confirmed}개",
                    page.pending_training
                )
            })
        })
    };
    view! {
        <Show when=move || !compact>
            <Filters filter/>
            <p class="library-training">{counts}</p>
            <div class="recordings-head" aria-hidden="true">
                <span>"내용"</span><span>"출처"</span><span>"길이"</span><span>"언어"</span>
                <span>"원문"</span><span>"정리본"</span><span>"복사"</span>
            </div>
        </Show>
        <ul class="recordings">
            <For each=move || shown.get() key=Clone::clone
                children=move |row| view! { <RecordingRow row workspace compact locked/> }/>
        </ul>
        <Show when=move || shown.with(Vec::is_empty)>
            <p class="empty-library" role="status">"이 조건에 맞는 녹음이 없습니다."</p>
        </Show>
    }
}

#[component]
fn RecordingRow(
    row: Row,
    workspace: Workspace,
    compact: bool,
    locked: Signal<bool>,
) -> impl IntoView {
    let Row { info, summary, day } = row;
    let id = info.id.clone();
    let save_state = Memo::new({
        let id = id.clone();
        move |_| workspace.review_save_state(&id)
    });
    let save_notice = move || {
        save_state.get().map(|state| match state {
            ReviewSaveState::Saving => "검수 내용 저장 중",
            ReviewSaveState::Failed => "검수 내용 저장 실패",
        })
    };
    let duration = duration_label(info.samples);
    let waiting = info.engine == "아직 받아쓰지 않음";
    let language = info
        .language
        .as_ref()
        .map_or_else(|| "—".to_owned(), language_name);
    let title = summary
        .as_ref()
        .and_then(|item| item.preview.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| info.name.clone());
    let original = summary.as_ref().map(|item| item.original);
    let cleanup = summary.as_ref().and_then(|item| item.cleanup);
    let source = summary.as_ref().map_or("—", source_text).to_owned();
    let keyboard = summary
        .as_ref()
        .is_some_and(|item| item.kind == RecordingKind::Dictation && item.preview.is_some());
    let shown = info.clone();
    let opened = info.clone();
    let copy_id = id.clone();
    let disabled = move || {
        workspace.busy.get() || locked.get() || save_state.get() == Some(ReviewSaveState::Saving)
    };
    let copy_label = format!("{title} 복사");
    let display_title = title.clone();
    let show_state = waiting || summary.is_none();
    let full_date = summary.and_then(|item| item.saved_at);
    view! {
        <li>
            {day.filter(|_|!compact).map(|day|view! {<h3 class="library-day">{day}</h3>})}
            <div class="recording-row">
                <button class="recording-button" aria-label=title.clone() aria-description=save_notice
                    aria-pressed=move || if workspace.is_selected(&id) { "true" } else { "false" }
                    disabled=disabled on:click=move |_| workspace.open(opened.clone())>
                    <span class="recording-name" title=display_title>{title.clone()}</span>
                    <span class="recording-source" title=full_date>{source}</span>
                    <span class="recording-length">{duration}</span>
                    <span class="recording-language">{language}</span>
                    <span class="recording-original">{original.map(|state|view!{<LabelBadge state/>})}</span>
                    <span class="recording-cleanup">{cleanup.map_or_else(||"—".into_any(),|state|view!{<LabelBadge state/>}.into_any())}</span>
                    <small class="recording-state" class:is-waiting=move || waiting && !workspace.completed_before_refresh(&shown)
                        class:is-alert=move || save_state.get() == Some(ReviewSaveState::Failed) aria-live="polite">{move || {
                        if let Some(notice) = save_notice() {
                            notice.to_owned()
                        } else if workspace.completed_before_refresh(&info) {
                            "받아쓰기 완료".to_owned()
                        } else if show_state {
                            info.engine.clone()
                        } else {
                            String::new()
                        }
                    }}</small>
                </button>
                <button class="row-copy" aria-label=copy_label title="복사" disabled=move || disabled() || waiting
                    on:click=move |_| workspace.copy_record(copy_id.clone(),keyboard.then_some(DictationText::Inserted))>
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true">
                        <rect x="8" y="8" width="13" height="13" rx="2"></rect>
                        <path d="M16 5V4a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v11a1 1 0 0 0 1 1h1"></path>
                    </svg>
                </button>
            </div>
        </li>
    }
}
