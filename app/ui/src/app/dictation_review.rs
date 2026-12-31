mod comparison;

use super::RuntimePlayback;
use crate::{
    api,
    language::language_name,
    library::{LabelBadge, duration_label, source_text},
    quick_review::{QuickOutput, SpeedButtons},
    workspace::Workspace,
};
use leptos::{ev, prelude::*, task::spawn_local};
use seamone_core::{
    dictation::{CleanupLabel, SaveCleanup, Source, joined_text},
    insert::Delivery,
    ipc::{DictationText, RecordingArgs, command},
    playback::PreviewSpeed,
    review::{Action, LabelState, SampleRange, Segment, Verdict, validate_text},
    review_flow::{ReviewFlow, ReviewMode, Ticket},
};
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Detail,
    Original,
    Cleanup,
}

#[derive(Clone, Copy)]
struct Editor {
    workspace: StoredValue<Workspace>,
    panel: RwSignal<Panel>,
    label: RwSignal<Option<CleanupLabel>>,
    base: RwSignal<Vec<Source>>,
    loading: RwSignal<bool>,
    edit: RwSignal<String>,
    speed: RwSignal<PreviewSpeed>,
    cursor: RwSignal<Option<(Ticket, u64)>>,
}

fn original_confirmed(segment: &Segment) -> bool {
    segment.verified.as_ref().is_some_and(|verified| {
        verified.revision() == segment.revision && verified.text() == segment.text
    })
}

fn confirmation(segment: &Segment, text: &str) -> Option<Action> {
    if original_confirmed(segment) || validate_text(text).is_err() {
        return None;
    }
    if segment.can_confirm_correction(text) {
        return Some(Action::CorrectAndConfirm {
            text: text.to_owned(),
        });
    }
    if text == segment.machine_text
        && text == segment.text
        && segment.verdict.is_none()
        && !segment.needs_review()
    {
        return Some(Action::Judge {
            verdict: Verdict::Yes,
        });
    }
    None
}

fn saved_text(label: &CleanupLabel) -> &str {
    label
        .edited
        .as_deref()
        .or_else(|| {
            label
                .transcript
                .as_ref()
                .map(seamone_core::dictation::Transcript::text)
        })
        .unwrap_or_default()
}

impl Editor {
    fn new(workspace: StoredValue<Workspace>) -> Self {
        Self {
            workspace,
            panel: RwSignal::new(Panel::Detail),
            label: RwSignal::new(None),
            base: RwSignal::new(Vec::new()),
            loading: RwSignal::new(false),
            edit: RwSignal::new(String::new()),
            speed: RwSignal::new(PreviewSpeed::Normal),
            cursor: RwSignal::new(None),
        }
    }

    fn sources(self) -> Vec<Source> {
        self.workspace
            .get_value()
            .segments
            .with(|lines| lines.iter().map(Source::from).collect())
    }

    fn load(self) {
        let w = self.workspace.get_value();
        let Some(info) = untrack(|| w.selected_recording()) else {
            return;
        };
        if self.loading.get_untracked() {
            return;
        }
        self.loading.set(true);
        w.error.set(String::new());
        spawn_local(async move {
            let reply = api::call_typed::<command::GetCleanupLabel>(RecordingArgs {
                recording_id: info.id.clone(),
            })
            .await;
            if self.loading.is_disposed() || !untrack(|| w.is_selected(&info.id)) {
                return;
            }
            self.loading.set(false);
            match reply {
                Ok(label) => self.update(label),
                Err(error) => w.error.set(error),
            }
        });
    }

    fn update(self, label: CleanupLabel) {
        self.base.set(untrack(|| self.sources()));
        self.edit.set(saved_text(&label).to_owned());
        self.label.set(Some(label));
    }

    fn stale(self) -> bool {
        self.label.with(|label| {
            label.as_ref().is_some_and(|label| {
                label.stale || (label.revision > 0 && self.base.get() != self.sources())
            })
        })
    }

    fn all_verified(self) -> bool {
        self.workspace
            .get_value()
            .segments
            .with(|lines| !lines.is_empty() && lines.iter().all(original_confirmed))
    }

    fn dirty(self) -> bool {
        match self.panel.get() {
            Panel::Detail => false,
            Panel::Original => self.workspace.get_value().draft_changed(),
            Panel::Cleanup => self.label.with(|label| {
                label
                    .as_ref()
                    .is_some_and(|label| self.edit.with(|text| text != saved_text(label)))
            }),
        }
    }

    fn blocked(self) -> bool {
        let w = self.workspace.get_value();
        self.loading.get() || w.busy.get() || w.saving_selected_review() || w.preparation_pending()
    }

    fn open(self, panel: Panel) {
        if untrack(|| self.blocked() || self.dirty()) {
            return;
        }
        let w = self.workspace.get_value();
        w.stop_label_playback();
        self.cursor.set(None);
        self.speed.set(PreviewSpeed::Normal);
        w.status.set(String::new());
        w.error.set(String::new());
        if panel == Panel::Detail {
            w.exit();
        } else {
            w.labeling.set(true);
        }
        if panel == Panel::Original {
            let mut lines = w.segments.get_untracked();
            if !lines.iter().all(original_confirmed) {
                lines.retain(|line| !original_confirmed(line));
            }
            w.start(ReviewMode::Browse, &lines);
        }
        self.panel.set(panel);
    }

    fn undo(self) {
        let w = self.workspace.get_value();
        match self.panel.get_untracked() {
            Panel::Original => w
                .draft
                .set(untrack(|| w.current()).map_or_else(String::new, |line| line.text)),
            Panel::Cleanup => self.edit.set(self.label.with_untracked(|label| {
                label
                    .as_ref()
                    .map_or_else(String::new, |label| saved_text(label).to_owned())
            })),
            Panel::Detail => {}
        }
    }

    fn can_save(self, confirm: bool) -> bool {
        if self.blocked() {
            return false;
        }
        let w = self.workspace.get_value();
        match self.panel.get() {
            Panel::Original if confirm => {
                self.speed.get() == PreviewSpeed::Normal
                    && w.flow.with(ReviewFlow::listened)
                    && w.current().is_some_and(|line| {
                        w.draft.with(|text| confirmation(&line, text).is_some())
                    })
            }
            Panel::Original => w.can_save_draft(),
            Panel::Cleanup => {
                let valid = self.edit.with(|text| validate_text(text).is_ok());
                let confirmed = self
                    .label
                    .with(|label| label.as_ref().is_some_and(|label| label.confirmed))
                    && !self.stale();
                valid
                    && if confirm {
                        self.all_verified() && (!confirmed || self.dirty())
                    } else {
                        self.dirty()
                            || self.stale()
                            || self.label.with(|label| {
                                label.as_ref().is_some_and(|label| label.edited.is_none())
                            })
                    }
            }
            Panel::Detail => false,
        }
    }

    fn save(self, confirm: bool) {
        if !untrack(|| self.can_save(confirm)) {
            return;
        }
        let w = self.workspace.get_value();
        w.preview.get_value().exit();
        if self.panel.get_untracked() == Panel::Cleanup {
            self.save_cleanup(confirm);
        } else if let Some(line) = untrack(|| w.current()) {
            let text = w.draft.get_untracked();
            if confirm {
                if let Some(action) = confirmation(&line, &text) {
                    w.save(action);
                }
            } else {
                w.save(Action::SaveDraft { text });
            }
        }
    }

    fn save_cleanup(self, confirm: bool) {
        let w = self.workspace.get_value();
        let (Some(info), Some(label)) = (
            untrack(|| w.selected_recording()),
            self.label.get_untracked(),
        ) else {
            return;
        };
        let request = SaveCleanup {
            recording_id: info.id.clone(),
            recording_revision: info.revision,
            sources: untrack(|| self.sources()),
            expected_revision: label.revision,
            edited: self.edit.get_untracked(),
            confirm,
        };
        w.busy.set(true);
        w.error.set(String::new());
        w.status.set(String::new());
        spawn_local(async move {
            let result = api::call_typed::<command::SaveCleanup>(request).await;
            w.busy.set(false);
            if self.label.is_disposed() || !untrack(|| w.is_selected(&info.id)) {
                return;
            }
            match result {
                Ok(saved) => {
                    self.update(saved);
                    w.refresh();
                    w.status.set(
                        if confirm {
                            "정리본을 확정했습니다."
                        } else {
                            "정리본 초안을 저장했습니다."
                        }
                        .into(),
                    );
                }
                Err(error) => w.error.set(error),
            }
        });
    }

    fn range(self) -> Option<SampleRange> {
        let w = self.workspace.get_value();
        if self.panel.get() == Panel::Original {
            return w.current().map(|line| line.range);
        }
        w.selected_recording().map(|r| SampleRange {
            start: 0,
            end: r.samples,
        })
    }

    fn review_playback(self) -> bool {
        self.panel.get() == Panel::Original && self.speed.get() == PreviewSpeed::Normal
    }

    fn play(self) {
        if untrack(|| self.blocked()) {
            return;
        }
        let w = self.workspace.get_value();
        if untrack(|| self.review_playback()) {
            w.play();
            return;
        }
        if let (Some(recording), Some(range)) = untrack(|| (w.selected_recording(), self.range())) {
            w.preview
                .get_value()
                .toggle_preview(recording, range, self.speed.get_untracked());
        }
    }

    fn select_speed(self, speed: PreviewSpeed) {
        if self.speed.get_untracked() == speed || untrack(|| self.blocked()) {
            return;
        }
        self.workspace.get_value().stop_label_playback();
        self.speed.set(speed);
        self.cursor.set(None);
    }

    fn position(self) -> u64 {
        let w = self.workspace.get_value();
        let Some(range) = self.range() else {
            return 0;
        };
        let at = if self.review_playback() {
            self.cursor.with(|cursor| {
                cursor.as_ref().and_then(|(ticket, at)| {
                    w.playback.with(|playback| {
                        playback
                            .as_ref()
                            .filter(|item| item.ticket == *ticket)
                            .map(|_| *at)
                    })
                })
            })
        } else {
            w.preview.get_value().preview_position()
        };
        at.unwrap_or(range.start).saturating_sub(range.start)
    }
}

fn space(event: &ev::KeyboardEvent) -> bool {
    event.key() == " "
        && !event.is_composing()
        && !event.repeat()
        && !event.alt_key()
        && !event.ctrl_key()
        && !event.meta_key()
        && !event.default_prevented()
        && !event
            .target()
            .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|element| {
                matches!(element.tag_name().as_str(), "INPUT" | "TEXTAREA" | "BUTTON")
                    || element.has_attribute("contenteditable")
            })
}

pub(super) fn bind_playback_toggle(workspace: &Workspace, toggle: impl Fn() + 'static) {
    let show_info = workspace.show_info;
    let listener = window_event_listener(ev::keydown, move |event| {
        if !show_info.get_untracked() && space(&event) {
            event.prevent_default();
            toggle();
        }
    });
    on_cleanup(move || listener.remove());
}

fn register_keys(editor: Editor) {
    let listener = window_event_listener(ev::keydown, move |event| {
        let w = editor.workspace.get_value();
        if event.is_composing()
            || event.repeat()
            || w.show_info.get_untracked()
            || !w.labeling.get_untracked()
        {
            return;
        }
        let key = event.key();
        if key == "Enter" && (event.meta_key() || event.ctrl_key()) {
            event.prevent_default();
            editor.save(true);
        } else if key == "Escape" {
            event.prevent_default();
            editor.open(Panel::Detail);
        } else if w.playback.with_untracked(Option::is_none) && space(&event) {
            event.prevent_default();
            editor.play();
        }
    });
    on_cleanup(move || listener.remove());
}

#[component]
pub(super) fn DictationReview(workspace: StoredValue<Workspace>) -> impl IntoView {
    let editor = Editor::new(workspace);
    let w = workspace.get_value();
    let preview = w.preview.get_value();
    editor.load();
    register_keys(editor);
    let focus = window_event_listener(ev::focus, move |_| {
        if untrack(|| editor.panel.get() != Panel::Original && !editor.dirty() && !editor.blocked())
        {
            editor.load();
        }
    });
    on_cleanup(move || focus.remove());
    Effect::new(move |_| {
        if editor.panel.get() == Panel::Original
            && w.flow.with(|flow| flow.frame().is_none())
            && editor.all_verified()
            && !editor.blocked()
        {
            editor.open(Panel::Cleanup);
        }
    });
    let detail = move || editor.panel.get() == Panel::Detail;
    let stamp = move || {
        w.dictation_summary().map(|item| {
            let origin = source_text(&item);
            item.saved_at
                .as_ref()
                .map_or_else(|| origin.to_owned(), |time| format!("{time} · {origin}"))
        })
    };
    view! {
        <section class="dictation-review" class:is-detail=detail aria-label="받아쓰기 상세와 라벨링">
            <QuickOutput quick=preview/>
            <header class="dictation-heading">
                <Show when=detail fallback=move ||view!{
                    <button class="back-detail" disabled=move || editor.blocked() || editor.dirty()
                        on:click=move |_|editor.open(Panel::Detail)>"상세로 돌아가기"</button>
                    <PanelButtons editor/>
                }>
                    <h1>"받아쓰기 상세"</h1>
                </Show>
                <span>{stamp}</span>
                <span>{move ||w.selected_recording().and_then(|recording|recording.language.as_ref().map(language_name))}</span>
            </header>
            <Show when=move ||editor.label.with(Option::is_some) fallback=move ||view!{
                <Show when=move ||editor.loading.get() fallback=move ||view!{
                    <button on:click=move |_|editor.load()>"받아쓰기 상세 다시 불러오기"</button>
                }><p role="status">"받아쓰기 상세를 불러오는 중입니다."</p></Show>
            }>
                <VoiceControls editor/>
                <Show when=detail fallback=move ||view!{
                    <Show when=move ||editor.panel.get()==Panel::Original fallback=move ||view!{<CleanupEditor editor/>}>
                        <OriginalEditor editor/>
                    </Show>
                    <EditorActions editor/>
                }>
                    <TranscriptCards editor/>
                </Show>
            </Show>
        </section>
    }
}

#[component]
fn PanelButtons(editor: Editor) -> impl IntoView {
    let tab = move |panel| move || (editor.panel.get() == panel).to_string();
    let disabled = move || editor.blocked() || editor.dirty();
    view! {
        <div class="label-tabs" role="group" aria-label="라벨링 단계">
            <button aria-pressed=tab(Panel::Original) disabled=disabled on:click=move |_|editor.open(Panel::Original)>
                "원문"
                <Show when=move ||editor.all_verified()><span class="label-badge is-confirmed">"확정됨"</span></Show>
            </button>
            <button aria-pressed=tab(Panel::Cleanup) disabled=disabled on:click=move |_|editor.open(Panel::Cleanup)>"정리본"</button>
        </div>
    }
}

#[component]
fn TranscriptCards(editor: Editor) -> impl IntoView {
    let w = editor.workspace.get_value();
    let transcript = move || editor.label.get().and_then(|label| label.transcript);
    let delivery = move || {
        editor.label.with(|label| {
            label.as_ref()?.delivery.map(|result| match result {
                Delivery::Inserted => "입력칸에 넣었습니다.",
                Delivery::Pasted => "입력칸에 붙여넣기 명령을 보냈습니다.",
                Delivery::Empty => "인식한 글이 없습니다.",
                Delivery::NoField
                | Delivery::NoPermission
                | Delivery::Failed
                | Delivery::Unsupported => "입력칸에 넣지 못해 복사 팝업을 표시했습니다.",
            })
        })
    };
    let copy = move |part| {
        if let Some(recording) = untrack(|| w.selected_recording()) {
            w.copy_record(recording.id, Some(part));
        }
    };
    let badge = move |original| {
        w.dictation_summary().and_then(|summary| {
            if original {
                Some(summary.original)
            } else {
                summary.cleanup
            }
        })
    };
    view! {
        <Show when=move ||delivery().is_some()>
            <p class="delivery-receipt">{delivery}</p>
        </Show>
        <article class="dictation-card">
            <header>
                <h2>"원문"</h2>
                {move ||badge(true).map(|state|view!{<LabelBadge state/>})}
                <button disabled=move ||editor.blocked() aria-label="원문 복사" on:click=move |_|copy(DictationText::Original)>"복사"</button>
            </header>
            <p class="dictation-copy">{move ||transcript().map(|data|data.raw)}</p>
        </article>
        <article class="dictation-card">
            <header>
                <h2>"정리본"</h2>
                {move ||badge(false).map(|state|view!{<LabelBadge state/>})}
                <Show when=move ||transcript().is_some_and(|data|data.cleaned.is_some())>
                    <button disabled=move ||editor.blocked() aria-label="정리본 복사" on:click=move |_|copy(DictationText::Cleaned)>"복사"</button>
                </Show>
            </header>
            <p class="dictation-copy">{move ||transcript().and_then(|data|data.cleaned)
                .unwrap_or_else(||"정리본이 없습니다. 위의 원문을 복사하거나 정리본을 직접 작성할 수 있습니다.".into())}</p>
            {move ||editor.label.get().and_then(|label|label.edited).map(|text|view!{
                <p class="saved-label"><strong>"저장한 정리본 라벨"</strong>" "{text}</p>
            })}
        </article>
        <div class="dictation-footer">
            <button class="primary" disabled=move ||editor.blocked() on:click=move |_|{
                editor.open(if untrack(||editor.all_verified()){Panel::Cleanup}else{Panel::Original});
            }>"라벨링 시작"</button>
        </div>
    }
}

#[component]
fn VoiceControls(editor: Editor) -> impl IntoView {
    let w = editor.workspace.get_value();
    let preview = w.preview.get_value();
    let duration = move || {
        editor
            .range()
            .map_or(0, |range| range.end.saturating_sub(range.start))
    };
    let on_position = Callback::new(move |point| editor.cursor.set(Some(point)));
    let on_speed = Callback::new(move |speed| editor.select_speed(speed));
    view! {
        <div class="dictation-transport">
            <div class="speech-track">
                <Show when=move ||w.playback.with(Option::is_none)>
                    <button class="primary" disabled=move ||editor.blocked() || duration()==0
                        on:click=move |_|editor.play()>{move ||if preview.preview_active() {"일시 정지"}else{"재생"}}</button>
                    <progress max=duration value=move ||editor.position() aria-label="재생 위치"></progress>
                </Show>
                {move ||w.playback.get().map(|playback|view!{
                    <RuntimePlayback workspace=w playback on_position/>
                })}
                <span class="position">{move ||format!("{} / {}",duration_label(editor.position()),duration_label(duration()))}</span>
            </div>
            <Show when=move ||editor.panel.get()!=Panel::Detail>
                <div class="dictation-speed">
                    <SpeedButtons speed=editor.speed choose=on_speed disabled=Signal::derive(move ||editor.blocked())/>
                    <p role="status" class:listened=move ||editor.review_playback() && w.flow.with(ReviewFlow::listened)>
                        {move ||if editor.panel.get()==Panel::Cleanup{
                            "정리본을 확정하면 원문과 정리본이 정리 모델의 학습 자료가 됩니다."
                        } else if editor.speed.get()!=PreviewSpeed::Normal{
                            "훑어 듣기입니다. 확정하려면 1배속으로 끝까지 들으세요."
                        } else if w.flow.with(ReviewFlow::listened) {
                            "1배속으로 끝까지 들었습니다."
                        } else {
                            "1배속으로 끝까지 들어야 확정할 수 있습니다."
                        }}
                    </p>
                </div>
            </Show>
        </div>
    }
}

#[component]
fn OriginalEditor(editor: Editor) -> impl IntoView {
    let w = editor.workspace.get_value();
    let verified = move || w.current().as_ref().is_some_and(original_confirmed);
    let has_next = move || w.flow.with(ReviewFlow::remaining) > 1;
    let multiple = move || w.segments.with(|lines| lines.len() > 1);
    let change_first = move || {
        w.current()
            .is_some_and(|line| !line.awaits_correction() && !original_confirmed(&line))
            && w.draft_changed()
    };
    view! {
        <article class="dictation-card">
            <header>
                <h2><label for="original-label">"원문 편집"</label></h2>
                <span>"들은 대로 정확히 고치세요"</span>
            </header>
            <Show when=multiple>
                <p>{move ||w.current().map(|line|format!("{} ~ {} · 남은 조각 {}개",duration_label(line.range.start),duration_label(line.range.end),w.flow.with(ReviewFlow::remaining)))}</p>
            </Show>
            <textarea id="original-label" rows="4" prop:value=move ||w.draft.get()
                disabled=move || w.saving_selected_review() || verified()
                on:input=move |event|w.draft.set(event_target_value(&event))></textarea>
            <Show when=verified>
                <p>"확정한 원문입니다. 확정을 취소하면 이 원문에 연결된 정리본도 초안이 됩니다."</p>
                <button disabled=move ||editor.blocked() ||w.flow.with(ReviewFlow::busy)
                    on:click=move |_| w.save(Action::Invalidate)>"원문 확정 취소"</button>
                <Show when=has_next>
                    <button disabled=move ||editor.blocked() on:click=move |_|w.skip()>"다음 조각"</button>
                </Show>
            </Show>
            <Show when=change_first>
                <p role="status">"처음 고친 원문은 초안을 저장하고 그 버전을 1배속으로 끝까지 들어야 확정할 수 있습니다."</p>
            </Show>
            <Show when=move ||!w.draft_valid()>
                <p role="alert">"공백을 제외한 글을 입력하세요. 최대 32,768바이트까지 저장할 수 있습니다."</p>
            </Show>
        </article>
    }
}

#[component]
fn CleanupEditor(editor: Editor) -> impl IntoView {
    let w = editor.workspace.get_value();
    let original = move || {
        w.segments.with(|lines| {
            let recording = w.selected_recording();
            joined_text(
                lines.iter().map(|line| line.text.as_str()),
                recording.as_ref().and_then(|item| item.language.as_ref()),
            )
        })
    };
    let field_draft = move || editor.label.get().and_then(|label| label.field_draft);
    let confirmed = move || {
        editor
            .label
            .with(|label| label.as_ref().is_some_and(|label| label.confirmed))
            && !editor.stale()
    };
    view! {
        <div class="label-columns">
            <article class="dictation-card">
                <header>
                    <h2>{move ||if editor.all_verified(){"확정 원문 (읽기 전용)"}else{"원문 (읽기 전용)"}}</h2>
                    <Show when=move || editor.all_verified()><LabelBadge state=LabelState::Confirmed/></Show>
                </header>
                <p class="readonly-label">{original}</p>
                {move ||editor.label.with(|label|comparison::changes(label.as_ref()?.transcript.as_ref()?))}
                <Show when=move || !editor.all_verified()><p role="status">"원문 확정 전에는 정리본을 확정할 수 없습니다."</p></Show>
            </article>
            <article class="dictation-card">
                <header>
                    <h2><label for="cleanup-label">"정리본 편집"</label></h2>
                    <Show when=move ||confirmed() && !editor.dirty()><LabelBadge state=LabelState::Confirmed/></Show>
                </header>
                <textarea rows="4" id="cleanup-label" disabled=move ||editor.blocked()
                    prop:value=move ||editor.edit.get() on:input=move |event|editor.edit.set(event_target_value(&event))></textarea>
                <Show when=move ||editor.stale()>
                    <p role="status">"원문이 바뀌어 이전 정리본을 초안으로 표시합니다. 원문과 함께 다시 확인하세요."</p>
                </Show>
                <Show when=move ||field_draft().is_some()>
                    <div class="field-draft">
                        <p>"입력칸에서 고친 글 · "{field_draft}</p>
                        <button disabled=move ||editor.blocked() ||editor.dirty()
                            on:click=move |_|if let Some(text)=untrack(field_draft){editor.edit.set(text);}>"정리본 초안으로 가져오기"</button>
                    </div>
                </Show>
                <Show when=move || editor.edit.with(|text|validate_text(text).is_err())>
                    <p role="alert">"공백을 제외한 글을 입력하세요. 최대 32,768바이트까지 저장할 수 있습니다."</p>
                </Show>
            </article>
        </div>
    }
}

#[component]
fn EditorActions(editor: Editor) -> impl IntoView {
    view! {
        <div class="dictation-footer label-actions">
            <span class="desktop-shortcut"><kbd>"Space"</kbd>" 재생 · "<kbd>"⌘ / Ctrl + Enter"</kbd>" 확정"</span>
            <Show when=move || editor.dirty()>
                <button disabled=move ||editor.blocked() on:click=move |_|editor.undo()>"변경 되돌리기"</button>
            </Show>
            <button disabled=move ||!editor.can_save(false) on:click=move |_|editor.save(false)>"초안 저장"</button>
            <button class="primary" disabled=move ||!editor.can_save(true) on:click=move |_|editor.save(true)>
                {move ||if editor.panel.get()==Panel::Original{"이대로 확정"}else{"정리본 확정"}}
            </button>
        </div>
    }
}
