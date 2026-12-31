mod dictation_review;

use crate::{
    capture::{Microphone, MicrophonePanel, RecordButton},
    handoff::{ReceivePanel, Receiving, SendPanel, Sending},
    language::{LanguageSetting, LanguageSettingRow, system_language},
    library::{Recordings, duration_label},
    model::ModelCard,
    onboarding::{PrivacyButton, PrivacyInfo},
    quick_review::{QuickReviewPanel, line_label, mark_label, names_speakers, range_label},
    setup::{KeyboardSettings, SetupScreen},
    timeline::CorrectionTimeline,
    workspace::{LibraryState, Playback, TranscriptionState, Workspace},
};
use dictation_review::DictationReview;
use leptos::{ev, prelude::*, task::spawn_local};
use seamone_core::{
    error_marks::{Half, overlaps},
    review::{Action, SampleRange, Verdict},
    review_flow::{Frame, ReviewFlow, ReviewMode, Ticket},
};
use std::{collections::HashSet, time::Duration};
use wasm_bindgen::JsCast;

#[component]
pub fn App() -> impl IntoView {
    let workspace = Workspace::new();
    workspace.refresh();
    workspace.load_review_access();
    workspace.model.watch();
    let language = LanguageSetting::new(system_language());
    language.load();
    let can_edit_review = Signal::derive(move || workspace.can_edit_review.get() == Some(true));
    let keyboard_detail =
        Memo::new(move |_| can_edit_review.get() && workspace.dictation_summary().is_some());
    let rail =
        Signal::derive(move || workspace.selected_recording().is_some() && !keyboard_detail.get());
    let browsing = Signal::derive(move || {
        !workspace.labeling.get()
            && workspace
                .flow
                .with(|flow| flow.frame().is_none() && flow.mode() == ReviewMode::Browse)
    });
    let quick_open = Signal::derive(move || workspace.quick.recording.with(Option::is_some));
    let show_capture_start = Signal::derive(move || browsing.get() && !quick_open.get());
    let show_intro_actions =
        Signal::derive(move || show_capture_start.get() && workspace.needs_intro());
    let inference_available = Signal::derive(move || {
        workspace
            .library
            .with(|page| page.as_ref().map(|page| page.inference_available))
    });
    let microphone = Microphone::new(workspace.busy);
    let open_ingested = Callback::new(move |info| workspace.open_ingested(info));
    let (sending, receiving) = follow_handoffs(&workspace, open_ingested);
    let correcting = move || {
        workspace
            .flow
            .with(|flow| flow.mode() == ReviewMode::Correction)
    };
    let setup = workspace.setup;
    setup.load(microphone);
    let in_library = Memo::new(move |_| setup.finished() || microphone.capturing());
    workspace.watch_dictation(
        microphone,
        Signal::derive(move || {
            in_library.get() && show_capture_start.get() && !microphone.capturing()
        }),
    );
    let intro_actions = Signal::derive(move || show_intro_actions.get() && in_library.get());
    let show_info = workspace.show_info;
    let on_library = Signal::derive(move || {
        show_capture_start.get() && workspace.selected_recording().is_none()
    });
    register_review_shortcuts(&workspace);
    let leave_quick = Callback::new(move |()| workspace.leave_quick());
    view! {
        <div class="app" class:is-setting-up=move || !in_library.get()>
            <Show when=move || in_library.get()>
                <TopBar workspace browsing quick_open/>
            </Show>
            <Show when=move || show_info.get()>
                <PrivacyInfo microphone can_add=intro_actions import_disabled=workspace.busy inference_available can_edit_review
                    on_dismiss=Callback::new(move |()| workspace.dismiss_info())
                    on_record=Callback::new(move |()| microphone.start())
                    on_import=Callback::new(move |()| workspace.import())/>
            </Show>
            <Show when=move || in_library.get() fallback=move || view! {
                <SetupScreen setup language model=workspace.model show_info microphone
                    on_finish=Callback::new(move |()| workspace.refresh())/>
            }>
                <div class="screen" class:is-reviewing=move || quick_open.get() class:is-correcting=correcting
                    class:is-library=move || on_library.get() class:has-rail=move || rail.get()>
                    <Show when=move || rail.get()>
                        <aside class="library-pane" aria-label="녹음 목록">
                            <Library workspace microphone browsing language compact=true/>
                        </aside>
                    </Show>
                    <main class="editor-pane">
                        <MicrophonePanel microphone
                            on_save=Callback::new(move |()| microphone.save(workspace.after_microphone_save()))/>
                        <p class="error" role="alert">{move || workspace.error.get()}</p>
                        <Show when=move || !quick_open.get()>
                            <p class="status" role="status" aria-label="작업 안내">{move || workspace.status.get()}</p>
                        </Show>
                        <SavedRecordingNotice workspace can_open=show_capture_start/>
                        <Show when=move || can_edit_review.get()>
                            <ReceivePanel receiving browsing=on_library on_saved=open_ingested/>
                        </Show>
                        <Show when=move || quick_open.get() fallback=move || view! {
                            <Show when=move || keyboard_detail.get() fallback=move || view! {
                                <RecordingPane workspace microphone browsing language sending/>
                            }><DictationReview workspace=StoredValue::new(workspace)/></Show>
                        }><QuickReviewPanel quick=workspace.quick segments=workspace.segments marks=workspace.marks
                            editable=can_edit_review
                            on_confirm=Callback::new(move |()| workspace.confirm_quick()) on_exit=leave_quick/></Show>
                    </main>
                    <Show when=move || can_edit_review.get() && quick_open.get()>
                        <CorrectionQueue workspace/>
                    </Show>
                    <Show when=correcting><CorrectionProgress workspace/></Show>
                </div>
            </Show>
        </div>
    }
}

/// Phones only send and desktops only receive, so each follows its own side once the host says which it is.
fn follow_handoffs(
    workspace: &Workspace,
    on_saved: Callback<seamone_core::review::RecordingInfo>,
) -> (Sending, Receiving) {
    let can_edit_review = workspace.can_edit_review;
    let sending = Sending::new();
    let receiving = Receiving::new();
    Effect::new(move |_| match can_edit_review.get() {
        Some(true) => receiving.follow(on_saved),
        Some(false) => sending.follow(),
        None => {}
    });
    (sending, receiving)
}

#[component]
fn RecordingPane(
    workspace: Workspace,
    microphone: Microphone,
    browsing: Signal<bool>,
    language: LanguageSetting,
    sending: Sending,
) -> impl IntoView {
    view! {
        <Show when=move || browsing.get()
            fallback=move || view! { <ReviewPanel workspace/> }>
            <Show when=move || workspace.selected_recording().is_some()
                fallback=move || view! { <Library workspace microphone browsing language compact=false/> }>
                <SavedTranscript workspace sending/>
            </Show>
        </Show>
    }
}

#[component]
fn TopBar(workspace: Workspace, browsing: Signal<bool>, quick_open: Signal<bool>) -> impl IntoView {
    let place = move || {
        if quick_open.get() {
            let editable = workspace.can_edit_review.get() == Some(true);
            return Some(if editable { "빠른 검수" } else { "듣기" });
        }
        if workspace.labeling.get() {
            return Some("라벨링");
        }
        workspace.flow.with(|flow| match flow.mode() {
            ReviewMode::Correction => Some("교정"),
            ReviewMode::Binary => Some("자동 전사문 검증"),
            ReviewMode::Browse if flow.frame().is_some() => Some("조각 편집"),
            ReviewMode::Browse => None,
        })
    };
    let can_close = move || browsing.get() && !quick_open.get() && workspace.can_close();
    view! {
        <header class="topbar">
            <div class="topbar-path">
                <span class="brand">
                    <svg width="22" height="20" viewBox="0 0 22 20" fill="none" aria-hidden="true">
                        <path d="M2 13V7M6.5 16V4M11 18V2M15.5 15V5M20 12V8" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"></path>
                    </svg>
                    "Seamone"
                </span>
                <nav class="crumbs" aria-label="경로">
                        <Show when=move || workspace.selected_recording().is_some() fallback=|| view! {
                            <span aria-current="page">"보관함"</span>
                        }>
                            <button class="crumb" disabled=move || !can_close() on:click=move |_| workspace.close()>"보관함"</button>
                            <span class="crumb-sep" aria-hidden="true">"/"</span>
                            <span class="crumb-current" aria-current=move || place().is_none().then_some("page")>
                                {move || workspace.selected_recording().map(|r| r.name)}
                            </span>
                            {move || place().map(|place| view! {
                                <span class="crumb-sep" aria-hidden="true">"/"</span>
                                <span aria-current="page">{place}</span>
                            })}
                        </Show>
                </nav>
            </div>
            <PrivacyButton show_info=workspace.show_info/>
        </header>
    }
}

fn register_review_shortcuts(workspace: &Workspace) {
    let workspace = *workspace;
    let swallow_space_release = StoredValue::new(false);
    let listener = window_event_listener(ev::keydown, move |event| {
        if event.is_composing() || workspace.labeling.get_untracked() {
            return;
        }
        if workspace.quick.recording.with_untracked(Option::is_some) {
            if workspace.can_edit_review.get_untracked() == Some(true) {
                quick_keydown(&workspace, &event, swallow_space_release);
            } else if event.key() == "Escape" {
                event.prevent_default();
                workspace.leave_quick();
            }
            return;
        }
        if event.repeat() {
            return;
        }
        let key = event.key();
        let mode = workspace.flow.get_untracked().mode();
        if key == "Escape"
            && (mode != ReviewMode::Browse || workspace.flow.get_untracked().frame().is_some())
        {
            event.prevent_default();
            workspace.exit();
            return;
        }
        let editing = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|e| {
                matches!(e.tag_name().as_str(), "TEXTAREA" | "INPUT")
                    || e.get_attribute("contenteditable").is_some()
            });
        if mode == ReviewMode::Correction
            && key == "Enter"
            && (event.ctrl_key() || event.meta_key())
        {
            event.prevent_default();
            workspace.save(Action::CorrectAndConfirm {
                text: workspace.draft.get_untracked(),
            });
            return;
        }
        if editing || mode == ReviewMode::Browse {
            return;
        }
        match key.as_str() {
            "n" | "N" => {
                event.prevent_default();
                workspace.skip();
            }
            " " => {
                event.prevent_default();
                workspace.play();
            }
            "1" if mode == ReviewMode::Binary => {
                event.prevent_default();
                workspace.save(Action::Judge {
                    verdict: Verdict::Yes,
                });
            }
            _ => {}
        }
    });
    let keyup = window_event_listener(ev::keyup, move |event| {
        if event.key() == " " && swallow_space_release.get_value() {
            swallow_space_release.set_value(false);
            event.prevent_default();
        }
    });
    on_cleanup(move || {
        listener.remove();
        keyup.remove();
    });
}

fn quick_keydown(
    workspace: &Workspace,
    event: &web_sys::KeyboardEvent,
    swallow_space_release: StoredValue<bool>,
) {
    let key = event.key();
    let quick = workspace.quick;
    let narrowing = quick.narrowing.with_untracked(Option::is_some);
    if key == "Enter" && !narrowing {
        return;
    }
    let target = key
        .parse::<usize>()
        .ok()
        .filter(|_| narrowing && key.len() == 1);
    if target.is_none()
        && !matches!(
            key.as_str(),
            " " | "Enter"
                | "ArrowLeft"
                | "ArrowRight"
                | "ArrowUp"
                | "Backspace"
                | "Escape"
                | "n"
                | "N"
        )
    {
        return;
    }

    event.prevent_default();
    if key == " " {
        swallow_space_release.set_value(true);
    }
    if event.repeat()
        || event.ctrl_key()
        || event.meta_key()
        || event.alt_key()
        || event.is_composing()
    {
        return;
    }
    match key.as_str() {
        " " if !narrowing => quick.flag(workspace.segments),
        "ArrowLeft" if narrowing => quick.choose(Half::Front),
        "ArrowRight" if narrowing => quick.choose(Half::Back),
        "Enter" if narrowing => quick.descend(),
        "ArrowUp" if narrowing => quick.up(),
        "Backspace" if narrowing => quick.cancel_step(),
        "n" | "N" if !narrowing => quick.skip(workspace.segments),
        "Escape" if narrowing => workspace.confirm_quick(),
        "Escape" => workspace.leave_quick(),
        _ => {
            if let Some(index) = target {
                quick.choose_target_at(workspace.segments, index);
            }
        }
    }
}

#[component]
fn Library(
    workspace: Workspace,
    microphone: Microphone,
    browsing: Signal<bool>,
    language: LanguageSetting,
    compact: bool,
) -> impl IntoView {
    let settings_open = RwSignal::new(false);
    let locked = move || !browsing.get() || workspace.quick.recording.with(Option::is_some);
    let has_recordings = move || {
        workspace.library.with(|page| {
            page.as_ref()
                .is_some_and(|page| !page.recordings.is_empty())
        })
    };
    view! {
        <section class="library" class:compact=compact aria-labelledby="library-heading">
            <div class="library-head">
                <div>
                    {if compact {
                        view! { <h2 id="library-heading">"녹음 보관함"</h2> }.into_any()
                    } else {
                        view! { <h1 id="library-heading">"녹음 보관함"</h1> }.into_any()
                    }}
                    <p class="library-count">{move || workspace.library.with(|page| page.as_ref()
                        .map(|page| format!("녹음 {}개 · 이 컴퓨터에만 저장합니다", page.recordings.len())))}</p>
                </div>
                <Show when=move || !locked()>
                    <div class="toolbar library-actions">
                        <button disabled=move || workspace.busy.get() on:click=move |_| workspace.import()>"음성 파일 가져오기"</button>
                        <RecordButton microphone/>
                    </div>
                </Show>
            </div>
            <Show when=move || !compact && (workspace.model.blocks_transcription() || workspace.model.unreachable())>
                <ModelCard model=workspace.model compact=true/>
            </Show>
            <LibraryLoadNotice workspace/>
            <Show when=move || !compact && !has_recordings()>
                <div class="empty-library">
                    <h2 class="empty-title">{move || match workspace.library.get() {
                        None => workspace.library_state.with(|state| if matches!(state, LibraryState::Failed(_)) {
                            "보관함을 불러오지 못했습니다"
                        } else {
                            "보관함을 불러오는 중입니다."
                        }),
                        Some(_) => "첫 녹음을 추가하세요",
                    }}</h2>
                    <Show when=move || microphone.supported.get() == Some(Ok(true))>
                        <p class="empty-shortcut"><kbd>{crate::shortcuts::Shortcuts::here().dictate}</kbd></p>
                        <p>"입력칸에서 단축키를 누르고 말해 보세요. 받아쓴 글과 녹음이 여기에 쌓입니다."</p>
                    </Show>
                    <p>"녹음 시작으로 바로 녹음하거나 WAV, MP3, AAC-LC M4A 파일을 가져오세요."</p>
                    <p>"녹음과 전사는 이 기기에 저장합니다."</p>
                </div>
            </Show>
            <Show when=has_recordings>
                <Recordings workspace=StoredValue::new(workspace) compact locked=Signal::derive(locked)/>
            </Show>
            <Show when=move || !locked()>
                <p class="input-help">"읽을 수 없는 음성은 WAV, MP3, AAC-LC M4A 파일을 다시 선택하세요. 선택을 취소하면 기존 녹음은 그대로 남습니다. 가져온 음성은 기기에 WAV 파일 하나로 저장합니다."</p>
                <details class="library-settings" on:toggle=move |event| {
                    settings_open.set(event_target::<web_sys::Element>(&event).has_attribute("open"));
                }>
                    <summary>"보관함 설정"</summary>
                    <LanguageSettingRow setting=language/>
                    <Show when=move || settings_open.get()>
                        <KeyboardSettings setup=workspace.setup microphone/>
                    </Show>
                    <button disabled=move || workspace.busy.get() || workspace.library_state.with(|state| matches!(state, LibraryState::Loading)) on:click=move |_| workspace.refresh()>"보관함 새로 불러오기"</button>
                    <Show when=move || workspace.can_edit_review.get() == Some(true)>
                        <p>{move || workspace.library.get().map(|page| format!("로컬 학습 대기 {}개 (원본 확인 재시도 {}개), 앱 내부 학습 엔진 준비 전",page.pending_training,page.retry_training))}</p>
                    </Show>
                </details>
            </Show>
        </section>
    }
}

#[component]
fn LibraryLoadNotice(workspace: Workspace) -> impl IntoView {
    view! {
        <Show when=move || workspace.library.with(Option::is_none) && workspace.library_state.with(|state| matches!(state, LibraryState::Loading))>
            <p role="status" aria-label="보관함 조회 안내">"보관함을 불러오는 중입니다."</p>
        </Show>
        <Show when=move || workspace.library_state.with(|state| matches!(state, LibraryState::Failed(_)))>
            <p class="error" role="alert" aria-label="보관함 조회 오류">{move || match workspace.library_state.get() {
                LibraryState::Failed(error) => error,
                _ => String::new(),
            }}</p>
            <p>"보관함을 다시 불러오세요. 저장한 녹음과 전사는 지우지 않습니다."</p>
            <Show when=move || workspace.library.with(Option::is_some)>
                <p>"기존 보관함 목록은 그대로 표시합니다."</p>
            </Show>
            <button on:click=move |_| workspace.refresh()>"보관함 다시 불러오기"</button>
        </Show>
    }
}

#[component]
fn SavedRecordingNotice(workspace: Workspace, can_open: Signal<bool>) -> impl IntoView {
    let needs_open = move || {
        workspace.saved_recording.with(|saved| {
            saved
                .as_ref()
                .is_some_and(|saved| !workspace.is_selected(&saved.id))
        })
    };
    view! {
        <Show when=move || workspace.saved_recording.with(Option::is_some)>
            <div class="saved-recording-notice">
                <p class="status" role="status" aria-label="녹음 저장 안내">{move || workspace.saved_recording.get()
                    .map(|recording| format!("{} · 녹음 보관함에 저장했습니다.{}", recording.name,
                        if needs_open() { " 저장한 녹음 열기로 확인하세요." } else { "" }))}</p>
                <div class="toolbar">
                    <Show when=needs_open>
                    <button disabled=move || workspace.busy.get() || !can_open.get()
                        || workspace.saved_recording.with(|info| info.as_ref().is_some_and(|r| workspace.saving_review(&r.id)))
                        on:click=move |_| {
                        if let Some(recording) = workspace.saved_recording.get_untracked() {
                            workspace.open(recording);
                        }
                    }>"저장한 녹음 열기"</button>
                    </Show>
                    <button on:click=move |_| workspace.saved_recording.set(None)>"저장 안내 닫기"</button>
                </div>
            </div>
        </Show>
    }
}

#[component]
fn CompletedLines(workspace: Workspace) -> impl IntoView {
    use seamone_core::ipc::{RecordingPageArgs, command::GetTranscriptionProgress};

    let lines = RwSignal::new(Vec::<String>::new());
    let pending = RwSignal::new(false);
    Effect::new(move |_| {
        let Some(recording) = untrack(|| workspace.selected_recording()) else {
            return;
        };
        let poll = move || {
            if pending.get_untracked() {
                return;
            }
            let Ok(offset) = lines.with_untracked(|lines| u32::try_from(lines.len())) else {
                return;
            };
            let args = RecordingPageArgs {
                recording_id: recording.id.clone(),
                offset,
            };
            pending.set(true);
            spawn_local(async move {
                let page = crate::api::call_typed::<GetTranscriptionProgress>(args).await;
                if pending.is_disposed() {
                    return;
                }
                pending.set(false);
                if let Ok(page) = page
                    && !page.is_empty()
                {
                    lines.update(|lines| lines.extend(page));
                }
            });
        };
        if let Ok(timer) = set_interval_with_handle(poll, Duration::from_millis(200)) {
            on_cleanup(move || timer.clear());
        }
    });
    view! {
        <Show when=move || lines.with(|lines| !lines.is_empty())>
            <section class="completed-lines" aria-label="인식이 끝난 줄">
                <h3>"인식이 끝난 줄 · "{move || lines.with(Vec::len)}</h3>
                <p>"받아쓰기를 모두 마치면 저장됩니다."</p>
                <ol>
                    <For each=move || 0..lines.with(Vec::len) key=|index| *index
                        children=move |index| view! { <li>{lines.with_untracked(|lines| lines[index].clone())}</li> }/>
                </ol>
            </section>
        </Show>
    }
}

#[component]
fn SavedTranscript(workspace: Workspace, sending: Sending) -> impl IntoView {
    let editable = Signal::derive(move || workspace.can_edit_review.get() == Some(true));
    let listening_only = Signal::derive(move || workspace.can_edit_review.get() == Some(false));
    let listenable = Signal::derive(move || workspace.quick_recording());
    let named = Memo::new(move |_| workspace.segments.with(|lines| names_speakers(lines)));
    view! {
        <Show when=move || workspace.selected_recording().is_some()>
            <section class="detail" aria-labelledby="transcript-heading"
                aria-busy=move || (!workspace.can_reload_transcript()).to_string()>
                <header class="detail-head">
                    <div class="detail-title">
                        <h1 class="recording-title">{move || workspace.selected_recording().map(|r| r.name)}</h1>
                        <p class="detail-meta">{move || workspace.selected_recording().map(|r| format!("{} · {}", duration_label(r.samples), r.engine))}</p>
                    </div>
                    <div class="toolbar detail-actions">
                        <Show when=move || editable.get()>
                            <button disabled=move || !workspace.can_use_transcript() on:click=move |_| workspace.export(true)>"저장한 글 복사"</button>
                            <button title="데스크톱에서는 본문만 저장하거나 발화별 시작과 끝 시각을 함께 저장할 수 있습니다."
                                disabled=move || !workspace.can_use_transcript() on:click=move |_| workspace.export(false)>"텍스트 파일로 저장"</button>
                            <button disabled=move || !workspace.can_use_transcript() on:click=move |_| workspace.start(ReviewMode::Correction,&workspace.segments.get_untracked())>"오류와 수정본 교정 목록"</button>
                            <button class="primary" disabled=move || workspace.quick_recording().is_none() on:click=move |_| workspace.start_quick()>"빠른 검수 시작"</button>
                        </Show>
                        <Show when=move || listening_only.get()>
                            <button class="primary" disabled=move || listenable.with(Option::is_none) on:click=move |_| workspace.start_quick()>
                                {move || if workspace.segments.with(Vec::is_empty) { "음성 듣기" } else { "전사 듣기" }}
                            </button>
                        </Show>
                    </div>
                </header>
                <Show when=move || listening_only.get()>
                    <SendPanel sending recording=listenable/>
                </Show>
                <Show when=move || workspace.saving_selected_review()>
                    <p role="status">"검수 내용을 저장하고 있습니다. 저장이 끝나면 이 녹음을 다시 편집하거나 내보낼 수 있습니다."</p>
                </Show>
                <Show when=move || !workspace.review_loaded.get() && !workspace.busy.get()>
                    <p>"저장한 글과 오류 표시를 확인하지 못했습니다. 수정본 새로 불러오기를 누르세요."</p>
                </Show>
                <Show when=move || workspace.review_loaded.get() && !workspace.has_transcription()
                    && workspace.transcription.get() != TranscriptionState::Running>
                    <p>"전사는 녹음 한 건당 10,000조각, 글자 데이터 2 MiB까지 저장합니다. 한도를 넘으면 전사를 멈추고 녹음은 보관함에 남깁니다."</p>
                    <TranscriptionPreparation workspace/>
                </Show>
                <Show when=move || workspace.transcription.get() == TranscriptionState::Running>
                    <CompletedLines workspace/>
                </Show>
                <div class="toolbar transcribe-actions">
                    <Show when=move || editable.get() || workspace.inference_available()>
                        <button class:primary=move || !workspace.has_transcription() disabled=move || !workspace.can_transcribe() on:click=move |_| workspace.transcribe()>
                            {move || match workspace.transcription.get() {
                                TranscriptionState::Running => "기기 안에서 받아쓰는 중",
                                TranscriptionState::Failed => "같은 녹음 다시 받아쓰기",
                                TranscriptionState::Idle => "기기 안에서 받아쓰기",
                            }}
                        </button>
                    </Show>
                    <button disabled=move || !workspace.can_reload_transcript() on:click=move |_| { workspace.refresh(); if let Some(info) = untrack(|| workspace.selected_recording()) { workspace.open(info); } }>"수정본 새로 불러오기"</button>
                </div>
                <Show when=move || workspace.preparation_pending()>
                    <p role="status">"이전 음성 준비를 정리하고 있습니다."</p>
                </Show>
                <Show when=move || editable.get()>
                    <details>
                        <summary>"조각별 검증"</summary>
                        <button disabled=move || !workspace.can_use_transcript() on:click=move |_| workspace.start(ReviewMode::Binary,&workspace.segments.get_untracked())>"자동 전사문 Yes/No 검증"</button>
                    </details>
                    <Show when=move || workspace.marks.with(|marks| !marks.is_empty())>
                        <h3>"표시한 오류 구간"</h3>
                        <ul>
                            <For each=move || workspace.marks.get() key=|mark| mark.id.clone()
                                children=move |mark| view! {
                                    <li>{mark_label(&mark)}{move || workspace.segments.with(|segments| {
                                        (!segments.iter().any(|s| mark.applies_to(s)))
                                            .then_some(" · 겹치는 전사 조각 없음")
                                    })}</li>
                                }/>
                        </ul>
                    </Show>
                    <p>"검증을 건너뛰어도 복사와 내보내기를 쓸 수 있습니다. 편집은 초안으로 저장되며 별도 확인 전에는 학습 정답이 아닙니다."</p>
                </Show>
                <Show when=move || !workspace.busy.get() && workspace.review_loaded.get() && workspace.has_transcription() && workspace.segments.with(Vec::is_empty)>
                    <p>"받아쓰기를 마쳤지만 인식된 글이 없습니다."</p>
                    <p>"음성이 담긴 다른 파일을 가져오거나 새로 녹음하세요. 이 녹음은 보관함에 남습니다."</p>
                </Show>
                <Show when=move || editable.get() && workspace.can_use_transcript()>
                    <p>"조각별로 듣고 편집하거나 빠른 검수에서 오류를 표시하세요. 저장한 글은 검수 전에도 내보낼 수 있습니다."</p>
                </Show>
                <h2 id="transcript-heading">"저장한 글"</h2>
                <ol class="segments">
                    <For each=move || workspace.segments.get() key=|s| (s.id.clone(),s.revision)
                        children=move |s| {
                            let text = s.text.clone();
                            let state = if s.verified.is_some() { "사람이 확인한 정답" } else if s.needs_review() { "수정본 확인 필요" } else { "미검증" };
                            let verdict = match s.verdict { Some(Verdict::Yes) => "자동 전사문 판정: Yes", Some(Verdict::No) => "자동 전사문 판정: No", None => "자동 전사문 판정 없음" };
                            let start = line_label(&s, named.get_untracked());
                            let line = StoredValue::new(s);
                            view! {
                                <li>
                                    <span class="line-time">{start}</span>
                                    <div class="line-body">
                                        <p class="transcript">{text}</p>
                                        <Show when=move || editable.get()>
                                            <p class="line-state">{state}" / "{verdict}</p>
                                        </Show>
                                    </div>
                                    <Show when=move || editable.get()>
                                        <button disabled=move || !workspace.can_use_transcript() on:click=move |_| workspace.start(ReviewMode::Browse,&[line.get_value()])>"이 조각 재생, 편집"</button>
                                    </Show>
                                </li>
                            }
                        }/>
                </ol>
            </section>
        </Show>
    }
}

#[component]
fn TranscriptionPreparation(workspace: Workspace) -> impl IntoView {
    view! {
        <section class="transcription-preparation" aria-labelledby="preparation-heading">
            <h3 id="preparation-heading">"받아쓰기 준비"</h3>
            <Show when=move || workspace.library.with(Option::is_some) fallback=move || view! {
                <p>{move || workspace.library_state.with(|state| match state {
                    LibraryState::Loading => "보관함을 불러온 뒤 엔진 지원 여부를 확인합니다.",
                    LibraryState::Failed(_) => "보관함 조회에 실패해 엔진 지원 여부를 확인하지 못했습니다. 녹음 보관함의 보관함 다시 불러오기를 누르세요.",
                    LibraryState::Ready => "보관함 정보를 다시 불러와 엔진 지원 여부를 확인하세요.",
                })}</p>
            }>
            <Show when=move || workspace.inference_available() fallback=|| view! {
                <p>"새 받아쓰기는 Whisper 엔진이 포함된 데스크톱 설치본에서 사용할 수 있습니다. 이 설치본에서는 저장한 녹음과 기존 전사를 열 수 있습니다."</p>
            }>
                <Show when=move || workspace.model.blocks_transcription() fallback=move || view! {
                    <Show when=move || workspace.model.unreachable() fallback=|| view! {
                        <p>"Whisper small 모델로 이 컴퓨터 안에서 받아씁니다. 음성과 글은 밖으로 보내지 않습니다."</p>
                    }>
                        <p class="error" role="alert">{move || format!("모델 상태를 확인하지 못했습니다. {}", workspace.model.error.get())}</p>
                        <button on:click=move |_| workspace.model.recheck()>"모델 상태 다시 확인"</button>
                    </Show>
                }>
                    <p>"Whisper small 모델을 다 받으면 이 녹음을 바로 받아쓸 수 있습니다."</p>
                    <ModelCard model=workspace.model compact=true/>
                </Show>
            </Show>
            </Show>
        </section>
    }
}

#[component]
fn CorrectionQueue(workspace: Workspace) -> impl IntoView {
    let pending = Memo::new(move |_| {
        workspace.marks.with(|marks| {
            workspace.segments.with(|segments| {
                marks
                    .iter()
                    .filter(|mark| {
                        workspace
                            .quick
                            .is_current_recording(&mark.recording_id, mark.recording_revision)
                    })
                    .filter(|mark| {
                        segments
                            .iter()
                            .any(|segment| segment.awaits_correction() && mark.applies_to(segment))
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            })
        })
    });
    view! {
        <aside class="correction-pane" aria-labelledby="correction-queue-heading">
            <h2 id="correction-queue-heading">"교정 대기"</h2>
            <Show when=move || workspace.review_loaded.get() fallback=move || view! {
                <Show when=move || !workspace.busy.get() fallback=|| view! { <p>"교정 목록을 불러오는 중입니다."</p> }>
                    <p>"저장한 글과 오류 표시를 확인하지 못했습니다."</p>
                    <button disabled=move || workspace.quick.saving.get() on:click=move |_| workspace.refresh_quick_results()>
                        "교정 목록 다시 불러오기"
                    </button>
                </Show>
            }>
                <Show when=move || pending.with(Vec::is_empty) fallback=move || view! {
                    <p class="queue-count">{move || format!("오류 {}개",pending.with(Vec::len))}</p>
                    <ol class="correction-marks">
                        <For each=move || pending.get() key=|mark| mark.id.clone() children=|mark| view! {
                            <li><span>{mark_label(&mark)}</span></li>
                        }/>
                    </ol>
                    <button disabled=move || !workspace.can_open_quick_correction() on:click=move |_| workspace.open_quick_correction()>
                        "교정 목록 열기"
                    </button>
                }>
                    <p>"교정을 기다리는 오류 구간이 없습니다."</p>
                </Show>
            </Show>
        </aside>
    }
}

#[component]
fn CorrectionProgress(workspace: Workspace) -> impl IntoView {
    let current = Memo::new(move |_| workspace.flow.with(|flow| flow.frame().cloned()));
    let selectable = Memo::new(move |_| workspace.can_select_correction());
    let remaining = Memo::new(move |_| workspace.flow.with(|flow| flow.frames().to_vec()));
    let choices = move || {
        remaining.with(|frames| {
            let pending: HashSet<_> = frames
                .iter()
                .map(|frame| (frame.id.as_str(), frame.revision))
                .collect();
            workspace.segments.with(|segments| {
                let named = names_speakers(segments);
                segments
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| pending.contains(&(s.id.as_str(), s.revision)))
                    .map(|(i, s)| (Frame::from(s), i + 1, line_label(s, named), s.text.clone()))
                    .collect::<Vec<_>>()
            })
        })
    };
    view! {
        <aside class="correction-pane" aria-labelledby="correction-progress-heading">
            <h2 id="correction-progress-heading">"교정할 조각"</h2>
            <p>{move || format!("남은 조각 {}개",remaining.with(Vec::len))}</p>
            <Show when=move || workspace.draft_changed()>
                <p role="status">"다음 조각으로 넘어가거나 목록에서 다른 조각을 고르려면 초안을 저장하거나 변경한 글을 되돌리세요."</p>
            </Show>
            <ol class="correction-marks correction-choices" on:keydown=|event| {
                if matches!(event.key().as_str(), " " | "Enter") {
                    event.stop_propagation();
                }
            }>
                <For each=choices key=|(frame, ..)| (frame.id.clone(), frame.revision)
                    children=move |(frame, number, label, text)| {
                        let target = frame.clone();
                        let active = Memo::new(move |_| current.with(|f| f.as_ref() == Some(&target)));
                        view! {
                            <li aria-current=move || active.get().to_string()>
                                <button type="button" disabled=move || active.get() || !selectable.get()
                                    on:click=move |_| workspace.select_correction(&frame)>
                                    <small>{format!("{number}번 · {label}")}</small>
                                    <span>{text}</span>
                                </button>
                            </li>
                        }
                    }/>
            </ol>
        </aside>
    }
}

#[component]
fn ReviewPanel(workspace: Workspace) -> impl IntoView {
    let current = Memo::new(move |_| workspace.current());
    let named = Memo::new(move |_| workspace.segments.with(|lines| names_speakers(lines)));
    let marks = Memo::new(move |_| {
        current.with(|current| {
            let Some(segment) = current else {
                return Vec::new();
            };
            workspace.marks.with(|marks| {
                marks
                    .iter()
                    .filter(|mark| {
                        mark.recording_id == segment.recording_id
                            && mark.recording_revision == segment.recording_revision
                            && overlaps(mark.range, segment.range)
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            })
        })
    });
    let ranges = Memo::new(move |_| {
        current.with(|current| {
            let Some(segment) = current else {
                return Vec::new();
            };
            marks.with(|marks| {
                marks
                    .iter()
                    .filter(|mark| mark.applies_to(segment))
                    .map(|mark| mark.range)
                    .collect::<Vec<_>>()
            })
        })
    });
    let correcting = move || {
        workspace
            .flow
            .with(|flow| flow.mode() == ReviewMode::Correction)
    };
    let position = RwSignal::new(None::<(Ticket, u64)>);
    let on_position = Callback::new(move |(ticket, at): (Ticket, u64)| {
        if let Some(segment) = current.get_untracked() {
            position.set(Some((
                ticket,
                at.clamp(segment.range.start, segment.range.end),
            )));
        }
    });
    let cursor = Signal::derive(move || {
        workspace.playback.with(|playback| {
            let playback = playback.as_ref()?;
            position.with(|position| {
                position
                    .as_ref()
                    .filter(|(ticket, _)| *ticket == playback.ticket)
                    .map(|(_, at)| *at)
            })
        })
    });
    let wav = Signal::derive(move || {
        workspace
            .playback
            .with(|playback| Some(Ok(playback.as_ref()?.wav.clone())))
    });
    view! {
        <section class="review" class:correction-workspace=correcting aria-labelledby="review-heading">
            <div class="review-header"><h2 id="review-heading">{move || match workspace.flow.get().mode() {
                ReviewMode::Binary => "자동 전사문 검증", ReviewMode::Correction => "수정본 그대로 확인", ReviewMode::Browse => "조각 편집",
            }}</h2><div class="review-header-actions">
                <button disabled=move || workspace.draft_changed() on:click=move |_| workspace.skip()>"다음 조각"<span class="desktop-shortcut">" (N)"</span></button>
                <button on:click=move |_| workspace.exit()>"나가기"<span class="desktop-shortcut">" (Esc)"</span></button>
            </div></div>
            <Show when=move || workspace.current().is_some() fallback=|| view! { <p>"이 목록에 남은 조각이 없습니다. 나가서 저장한 글을 사용할 수 있습니다."</p> }>
                <Show when=correcting fallback=move || view! {
                    <p role="status">{move || format!("남은 조각 {}개",workspace.flow.get().remaining())}</p>
                    <p class="transcript" aria-live="polite">{move || current.get().map(|s| s.text)}</p>
                    <p>{move || current.get().map(|s| format!("음성 구간 {}~{} ms",s.range.start/16,s.range.end/16))}</p>
                }>
                    <div class="review-state">
                        <h3>"전체 조각 음성"</h3>
                        <span class="position">{move || current.get().map(|s| line_label(&s, named.get()))}</span>
                    </div>
                    {move || current.get().filter(|s| s.range.end > s.range.start).map(|s| view! {
                        <CorrectionTimeline selected=s segments=workspace.segments marks wav cursor/>
                    })}
                </Show>
                <Show when=move || workspace.preparation_pending() && !workspace.flow.with(ReviewFlow::busy)>
                    <p role="status">"이전 음성 준비를 정리하고 있습니다."</p>
                </Show>
                <div class="segment-transport">
                    <button class="primary" disabled=move || workspace.flow.with(ReviewFlow::busy) || workspace.preparation_pending() on:click=move |_| workspace.play()>
                        {move || if workspace.flow.get().listened() { "다시 재생" } else { "구간 재생" }}
                        <span class="desktop-shortcut">" (Space)"</span>
                    </button>
                    {move || workspace.playback.get().map(|playback| view! { <RuntimePlayback workspace playback on_position/> })}
                    <p role="status" class:listened=move || workspace.flow.with(ReviewFlow::listened)>
                        {move || if workspace.flow.get().listened() { "이 수정본의 음성을 끝까지 들었습니다." } else { "현재 조각을 끝까지 들으면 확인 버튼을 쓸 수 있습니다." }}
                    </p>
                </div>
                <Show when=move || workspace.flow.get().mode() == ReviewMode::Binary fallback=move || view! { <CorrectionEditor workspace ranges/> }>
                    <p>"글이 음성과 그대로 같습니까? 잘 안 들리거나 구간이 잘렸다면 검증하지 않고 나갈 수 있습니다."</p>
                    <div class="verdicts">
                        <button disabled=move || !workspace.can_accept_original() on:click=move |_| workspace.save(Action::Judge { verdict: Verdict::Yes })>"Yes, 그대로 맞음 (1)"</button>
                        <button disabled=move || !workspace.flow.get().listened() || workspace.flow.get().busy() on:click=move |_| workspace.save(Action::Judge { verdict: Verdict::No })>"No, 다름"</button>
                    </div>
                </Show>
            </Show>
        </section>
    }
}

#[component]
fn CorrectionEditor(workspace: Workspace, ranges: Memo<Vec<SampleRange>>) -> impl IntoView {
    view! {
        <div class="correction-texts">
            <Show when=move || workspace.flow.with(|flow| flow.mode() == ReviewMode::Correction)>
                <section class="original-transcript" aria-labelledby="original-heading">
                    <h3 id="original-heading">"자동 전사 원문"</h3>
                    <p class="transcript">{move || workspace.current().map(|segment| segment.machine_text)}</p>
                </section>
            </Show>
            <div class="draft-area">
                <label for="draft-text">"수정 초안"</label>
                <textarea id="draft-text" rows="5" aria-describedby="draft-feedback"
                    aria-invalid=move || (!workspace.draft_valid()).to_string()
                    prop:value=move || workspace.draft.get() disabled=move || workspace.flow.get().busy()
                    on:input=move |event| workspace.draft.set(event_target_value(&event))/>
                <p id="draft-feedback" aria-live="polite" class:error=move || !workspace.draft_valid()>
                    {move || workspace.current().and_then(|s| workspace.draft.with(|text| s.correction_error(text))).map(|error| error.to_string())}
                </p>
            </div>
        </div>
        <p class="editor-help">"들은 말을 그대로 적으세요. 초안을 저장해 전사가 바뀌면 확정하기 전에 다시 들어야 합니다."</p>
        <div class="toolbar correction-save">
            <button disabled=move || !workspace.can_save_draft() on:click=move |_| workspace.save(Action::SaveDraft { text:workspace.draft.get_untracked() })>"초안 저장"</button>
            <Show when=move || workspace.flow.get().mode() == ReviewMode::Correction>
                <button class="primary" disabled=move || !workspace.can_confirm_draft()
                    on:click=move |_| workspace.save(Action::CorrectAndConfirm { text:workspace.draft.get_untracked() })>
                    "이대로 교정 확정"<span class="desktop-shortcut">" (Ctrl/Command+Enter)"</span>
                </button>
            </Show>
        </div>
        <Show when=move || workspace.flow.get().mode() == ReviewMode::Correction>
            {move || ranges.with(|spans| (!spans.is_empty()).then(|| {
                let labels = spans.iter().copied().map(range_label).collect::<Vec<_>>();
                view! { <p>"표시한 오류 구간 "{labels.join(", ")}</p> }
            }))}
        </Show>
        <Show when=move || workspace.current().is_some_and(|s| s.verified.is_none() && s.error_marked_text.is_some())>
            <button disabled=move || workspace.flow.get().busy() on:click=move |_| workspace.save(Action::DismissErrorMark)>"이 조각의 오류 판정 해제"</button>
        </Show>
        <Show when=move || workspace.current().is_some_and(|s| s.error_marked_text.is_none() || s.verdict.is_some() || s.verified.is_some())>
            <button disabled=move || workspace.flow.get().busy() on:click=move |_| workspace.save(Action::Invalidate)>
                {move || if workspace.current().is_some_and(|s| s.rejected_text_unchanged(&s.text)) { "처음 판정 취소하고 다시 검수" } else { "검증 취소, 다시 확인 목록에 남기기" }}
            </button>
        </Show>
    }
}

#[component]
fn RuntimePlayback(
    workspace: Workspace,
    playback: Playback,
    on_position: Callback<(Ticket, u64)>,
) -> impl IntoView {
    use seamone_core::{
        ipc::{EmptyArgs, command},
        playback::{Action as Transport, State},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let range = untrack(|| workspace.current()).map(|segment| segment.range);
    let position = RwSignal::new(range.map_or(0, |range| range.start));
    let state = RwSignal::new(State::Playing);
    let dragging = RwSignal::new(false);
    let controls = Arc::new(crate::transport::Controls::new(playback));
    let heard = RwSignal::new(false);
    let pending = Arc::new(AtomicBool::new(false));
    let polling = Arc::clone(&controls);
    let poll = move || {
        if !polling.active() || pending.swap(true, Ordering::Relaxed) {
            return;
        }
        let pending = Arc::clone(&pending);
        let controls = Arc::clone(&polling);
        spawn_local(async move {
            let result = crate::api::call_typed::<command::GetPlaybackStatus>(EmptyArgs {}).await;
            pending.store(false, Ordering::Relaxed);
            if !controls.active() {
                return;
            }
            let playback = controls.playback();
            match result {
                Ok(status) => {
                    if workspace.observe_playback(playback, &status) {
                        controls.observe(status.state);
                        state.set(status.state);
                        heard.set(status.heard);
                        if !dragging.get_untracked() {
                            position.set(status.position);
                            on_position.run((playback.ticket.clone(), status.position));
                        }
                    }
                }
                Err(error) => workspace.playback_error(&playback.ticket, error),
            }
        });
    };
    poll();
    let timer = set_interval_with_handle(poll, Duration::from_millis(40)).ok();
    let cleanup = Arc::clone(&controls);
    on_cleanup(move || {
        cleanup.close(Workspace::stop_session);
        if let Some(timer) = timer {
            timer.clear();
        }
    });
    let control = controls.callback(&workspace);
    if workspace.labeling.get_untracked() {
        let keys = Arc::clone(&controls);
        dictation_review::bind_playback_toggle(&workspace, move || control.run(keys.toggle()));
    }
    let session = controls.playback().session.clone();
    view! {
        <div class="runtime-playback" data-runtime-playback=session>
            <button on:click=move |_| control.run(controls.toggle())>
                {move || match state.get() { State::Playing => "일시 정지", State::Finished => "처음부터 재생", _ => "이어 재생" }}
            </button>
            <button on:click=move |_| control.run(Transport::Stop)>"재생 멈추기"</button>
            {range.map(|range| view! {
                <input type="range" min=range.start max=range.end step="1" prop:value=move || position.get()
                    aria-label="현재 조각 재생 위치"
                    on:pointerdown=move |_| dragging.set(true)
                    on:pointerup=move |_| dragging.set(false)
                    on:pointercancel=move |_| dragging.set(false)
                    on:input=move |event| {
                        dragging.set(true);
                        if let Ok(at) = event_target_value(&event).parse::<u64>() {
                            position.set(at);
                        }
                    }
                    on:change=move |event| {
                        if let Ok(at) = event_target_value(&event).parse::<u64>() {
                            control.run(Transport::Seek { at });
                        }
                        dragging.set(false);
                    }
                    on:blur=move |_| dragging.set(false)/>
            })}
            <Show when=move || state.get() == State::Finished && !heard.get()>
                <p role="status">"건너뛴 구간이 있습니다. 그 구간도 끝까지 재생하세요."</p>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{test_view::owner, timeline::ReviewTimeline};
    use seamone_core::{
        error_marks::ErrorMark,
        review::{LibraryPage, RecordingInfo, Segment},
    };
    use serde_json::json;

    fn render_library(&workspace: &Workspace) -> String {
        let browsing = Signal::derive(|| true);
        let microphone = Microphone::detached(workspace.busy);
        let language = LanguageSetting::new(None);
        untrack(|| {
            view! { <Library workspace microphone browsing language compact=true/><SavedTranscript workspace sending=Sending::new()/> }.to_html()
        })
    }

    fn disabled(html: &str, label: &str) -> bool {
        html.split("<button")
            .skip(1)
            .filter_map(|button| button.split_once("</button>"))
            .filter_map(|(button, _)| button.split_once('>'))
            .find(|(_, content)| content.contains(label))
            .unwrap_or_else(|| panic!("expected button with text {label}"))
            .0
            .contains("disabled")
    }

    #[test]
    fn first_transcription_distinguishes_unknown_support_and_retry() {
        owner().with(|| {
            let workspace = Workspace::editing();
            let imported = RecordingInfo {
                id: "r".into(),
                name: "회의.wav".into(),
                samples: 256_000,
                revision: 1,
                engine: "아직 받아쓰지 않음".into(),
                model: String::new(),
                language: None,
            };
            workspace.open_ingested(imported.clone());
            workspace.busy.set(false);
            workspace.review_loaded.set(true);
            workspace
                .library_state
                .set(LibraryState::Failed("목록 조회 실패".into()));
            let unknown = render_library(&workspace);
            assert!(unknown.contains("보관함 다시 불러오기"));
            assert!(unknown.contains("엔진 지원 여부를 확인하지 못했습니다"));
            assert!(!unknown.contains("데스크톱 설치본"));
            assert!(disabled(&unknown, "기기 안에서 받아쓰기"));
            workspace.library_state.set(LibraryState::Ready);
            workspace.library.set(Some(LibraryPage {
                summaries: std::collections::BTreeMap::new(),
                recordings: vec![imported],
                info_seen: true,
                pending_training: 0,
                retry_training: 0,
                inference_available: false,
            }));
            let unsupported = render_library(&workspace);
            assert!(unsupported.contains("Whisper 엔진이 포함된 데스크톱 설치본"));
            assert!(disabled(&unsupported, "기기 안에서 받아쓰기"));
            workspace
                .library
                .update(|page| page.as_mut().unwrap().inference_available = true);
            workspace.transcription.set(TranscriptionState::Failed);
            let retry = render_library(&workspace);
            assert!(retry.contains("<h1 class=\"recording-title\">회의.wav</h1>"));
            assert!(retry.contains("Whisper small 모델로 이 컴퓨터 안에서 받아씁니다"));
            assert!(disabled(&retry, "같은 녹음 다시 받아쓰기"));
            workspace
                .model
                .receive(Err("get_model_download 권한이 없습니다.".into()), None);
            let refused = render_library(&workspace);
            assert!(
                refused.contains(
                    "모델 상태를 확인하지 못했습니다. get_model_download 권한이 없습니다."
                )
            );
            assert!(refused.contains("모델 상태 다시 확인"));
            assert!(!refused.contains("이 컴퓨터 안에서 받아씁니다"));
            workspace.model.error.set(String::new());
            workspace
                .model
                .receive(Ok(seamone_core::model::Download::Ready), None);
            let retry = render_library(&workspace);
            assert!(retry.contains("10,000조각"));
            assert!(!disabled(&retry, "같은 녹음 다시 받아쓰기"));
            assert!(disabled(&retry, "저장한 글 복사"));
            assert!(disabled(&retry, "빠른 검수 시작"));
            workspace.transcribe();
            let pending = render_library(&workspace);
            assert!(pending.contains("aria-busy=\"true\""));
            assert!(disabled(&pending, "기기 안에서 받아쓰는 중"));
        });
    }

    fn timed_line() -> Segment {
        serde_json::from_value(json!({
            "id":"a","recording_id":"r","recording_revision":1,"revision":2,
            "range":{"start":192_000,"end":220_800},
            "machine_text":"다음 회의는 금요일입니다.",
            "text":"다음 회의는 금요일입니다.",
            "machine_timing":[
                {"text":"다음 ", "range":{"start":192_000,"end":198_400}},
                {"text":"회의는 ", "range":{"start":198_400,"end":208_000}},
                {"text":"금요일입니다.", "range":{"start":208_000,"end":220_800}}
            ],
            "verdict":null,"needs_correction":true,"verified":null
        }))
        .unwrap()
    }

    fn edited_line() -> Segment {
        Segment {
            id: "b".into(),
            machine_text: "목요일입니다.".into(),
            machine_timing: Some(vec![seamone_core::TimedText {
                text: "목요일입니다.".into(),
                range: SampleRange {
                    start: 203_200,
                    end: 228_000,
                },
            }]),
            text: "잠깐만요, 목요일이요.".into(),
            range: SampleRange {
                start: 202_400,
                end: 230_400,
            },
            ..timed_line()
        }
    }

    #[test]
    fn exiting_while_saving_keeps_unrelated_recordings_available() {
        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                let selected = RecordingInfo {
                    id: "r".into(),
                    name: "저장 중인 회의.wav".into(),
                    samples: 256_000,
                    revision: 1,
                    engine: "test".into(),
                    model: String::new(),
                    language: None,
                };
                let other = RecordingInfo {
                    id: "other".into(),
                    name: "다른 회의.wav".into(),
                    ..selected.clone()
                };
                workspace.library.set(Some(LibraryPage {
                    summaries: std::collections::BTreeMap::new(),
                    recordings: vec![selected.clone(), other],
                    info_seen: true,
                    pending_training: 0,
                    retry_training: 0,
                    inference_available: true,
                }));
                workspace.open(selected);
                workspace.busy.set(false);
                workspace.review_loaded.set(true);
                workspace.segments.set(vec![timed_line()]);
                workspace.start(ReviewMode::Correction, &workspace.segments.get());
                workspace.save(Action::SaveDraft {
                    text: "새로운 회의".into(),
                });
                workspace.exit();
                let html = render_library(&workspace);
                assert!(html.contains("검수 내용을 저장하고 있습니다."));
                assert!(html.contains("aria-busy=\"true\""));
                for label in [
                    "저장 중인 회의.wav",
                    "수정본 새로 불러오기",
                    "빠른 검수 시작",
                    "오류와 수정본 교정 목록",
                    "자동 전사문 Yes/No 검증",
                    "이 조각 재생, 편집",
                    "저장한 글 복사",
                    "텍스트 파일로 저장",
                ] {
                    assert!(disabled(&html, label), "{label}");
                }
                assert!(!disabled(&html, "다른 회의.wav"));
                assert!(!disabled(&html, "음성 파일 가져오기"));
            });
        });
    }

    #[test]
    fn leaving_playback_preparation_keeps_text_actions_and_correction_available() {
        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                workspace.open(RecordingInfo {
                    id: "r".into(),
                    name: "회의.wav".into(),
                    samples: 256_000,
                    revision: 1,
                    engine: "test".into(),
                    model: String::new(),
                    language: None,
                });
                workspace.busy.set(false);
                workspace.review_loaded.set(true);
                workspace.segments.set(vec![timed_line()]);
                assert!(!disabled(&render_library(&workspace), "빠른 검수 시작"));
                workspace.start(ReviewMode::Correction, &workspace.segments.get());
                workspace.play();
                workspace.exit();
                let html = render_library(&workspace);
                assert!(disabled(&html, "빠른 검수 시작"));
                for label in [
                    "오류와 수정본 교정 목록",
                    "저장한 글 복사",
                    "텍스트 파일로 저장",
                ] {
                    assert!(!disabled(&html, label), "{label}");
                }
                workspace.start(ReviewMode::Correction, &workspace.segments.get());
                let panel = view! { <ReviewPanel workspace/> }.to_html();
                assert!(disabled(&panel, "구간 재생"));
                assert!(panel.contains("이전 음성 준비를 정리하고 있습니다."));
                assert!(disabled(&panel, "이대로 교정 확정"));
                workspace.draft.set("다음 회의는 목요일입니다.".into());
                let edited = view! { <ReviewPanel workspace/> }.to_html();
                assert!(!disabled(&edited, "초안 저장"));
            });
        });
    }

    #[test]
    fn correction_list_distinguishes_two_lines_with_the_same_range() {
        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                let first = timed_line();
                let second = Segment {
                    range: first.range,
                    ..edited_line()
                };
                workspace.segments.set(vec![first.clone(), second.clone()]);
                workspace.review_loaded.set(true);
                workspace.start(ReviewMode::Correction, &workspace.segments.get());

                let html = view! { <CorrectionProgress workspace/> }.to_html();
                assert_eq!(html.matches("<button").count(), 2, "{html}");
                assert!(disabled(&html, &first.text));
                assert!(!disabled(&html, &second.text));
                assert!(html.contains("1번 · 0:12.000 ~ 0:13.800"));
                assert!(html.contains("2번 · 0:12.000 ~ 0:13.800"));
                let target = Frame::from(&second);
                for draft in ["아직 저장하지 않은 교정", "  "] {
                    workspace.draft.set(draft.into());
                    let html = view! { <CorrectionProgress workspace/> }.to_html();
                    assert!(disabled(&html, &second.text));
                    assert!(html.contains("초안을 저장하거나"));
                    workspace.select_correction(&target);
                    assert_eq!(workspace.draft.get(), draft);
                    assert_eq!(workspace.current().as_ref(), Some(&first));
                    let panel = view! { <ReviewPanel workspace/> }.to_html();
                    assert!(disabled(&panel, "다음 조각"));
                    workspace.skip();
                    assert_eq!(workspace.draft.get(), draft);
                    assert_eq!(workspace.current().as_ref(), Some(&first));
                }
                workspace.draft.set(first.text.clone());
                workspace.select_correction(&target);
                assert_eq!(workspace.draft.get(), second.text);
                let html =
                    view! { <CorrectionProgress workspace/><ReviewPanel workspace/> }.to_html();
                assert!(!disabled(&html, &first.text));
                assert!(disabled(&html, &second.text));
                let (_, selected) = html.split_once("aria-label=\"교정할 전사\"").unwrap();
                let (selected, context) = selected
                    .split_once("aria-label=\"같은 시간대의 전사\"")
                    .unwrap();
                assert!(selected.contains(&second.text));
                assert!(context.contains("금요일입니다."));
                assert_eq!(workspace.segments.get(), [first, second]);
            });
        });
    }

    #[test]
    fn selecting_a_correction_clears_the_old_playback_even_when_returning_to_the_same_line() {
        use seamone_core::playback::{State, Status};

        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                let first = timed_line();
                let second = edited_line();
                workspace.segments.set(vec![first.clone(), second.clone()]);
                workspace.review_loaded.set(true);
                workspace.start(ReviewMode::Correction, &workspace.segments.get());
                let ticket = workspace
                    .flow
                    .try_update(|flow| flow.play().unwrap())
                    .unwrap();
                workspace.flow.update(|flow| assert!(flow.loaded(&ticket)));
                let old = Playback {
                    ticket,
                    session: "first".into(),
                    wav: String::new(),
                };
                workspace.playback.set(Some(old.clone()));
                let ended = Status {
                    session: Some(old.session.clone()),
                    state: State::Finished,
                    position: first.range.end,
                    heard: true,
                    error: None,
                };
                assert!(workspace.observe_playback(&old, &ended));
                assert!(workspace.can_confirm_draft());
                workspace.select_correction(&Frame::from(&first));
                assert_eq!(workspace.proof.get(), ended.session);
                for line in [&second, &first] {
                    workspace.select_correction(&Frame::from(line));
                    assert_eq!(workspace.current().as_ref(), Some(line));
                    assert_eq!(workspace.draft.get(), line.text);
                    assert!(!workspace.observe_playback(&old, &ended));
                    workspace.playback_error(&old.ticket, "이전 재생 실패".into());
                    assert_eq!(workspace.error.get(), "");
                    assert!(workspace.playback.get().is_none());
                    assert!(workspace.proof.get().is_none());
                    assert!(!workspace.can_confirm_draft());
                    let html = view! { <ReviewPanel workspace/> }.to_html();
                    assert!(!html.contains("timeline-playhead"));
                    assert!(html.contains(&format!(
                        "data-start=\"{}\" data-end=\"{}\"",
                        line.range.start, line.range.end
                    )));
                }
            });
        });
    }

    fn render_timeline(selected: Segment, mut context: Vec<Segment>, at: u64) -> String {
        context.push(selected.clone());
        let segments = RwSignal::new(context);
        let marks = Memo::new(|_| Vec::new());
        let wav = Signal::derive(|| None);
        let cursor = Signal::derive(move || Some(at));
        untrack(|| view! { <CorrectionTimeline selected segments marks wav cursor/> }.to_html())
    }

    fn trailing_silence() -> Segment {
        let mut line = timed_line();
        line.range.end = 250_000;
        line.machine_timing.as_mut().unwrap().truncate(1);
        line.text = "다음 ".into();
        line.machine_text.clone_from(&line.text);
        assert!(line.display_timing().is_some());
        line
    }

    fn render_review(workspace: &Workspace, range: SampleRange, searching: bool) -> String {
        let quick = workspace.quick;
        quick
            .recording
            .set(Some(seamone_core::review::RecordingInfo {
                id: "r".into(),
                name: "회의".into(),
                samples: 256_000,
                revision: 1,
                engine: "test".into(),
                model: "test".into(),
                language: None,
            }));
        let segments = workspace.segments;
        let marks = workspace.marks;
        let wav = Signal::derive(|| None);
        let cursor = Signal::derive(|| None);
        untrack(|| {
            view! { <ReviewTimeline quick segments marks range wav cursor searching/> }.to_html()
        })
    }

    #[test]
    fn review_skips_empty_word_rows_but_keeps_the_full_line_during_search() {
        owner().with(|| {
            let workspace = Workspace::editing();
            workspace.segments.set(vec![trailing_silence()]);
            for searching in [false, true] {
                let html = render_review(&workspace, edited_line().range, searching);
                assert!(!html.contains("timeline-line"));
                assert!(html.contains("이 범위에 전사문이 없습니다."));
                assert_eq!(html.contains("다음 "), searching);
            }
        });
    }

    #[test]
    fn correction_shows_saved_words_between_spectrum_and_errors() {
        owner().with(|| {
            let workspace = Workspace::editing();
            workspace.marks.set(serde_json::from_value(json!([
                {"id":"m","recording_id":"r","recording_revision":1,"range":{"start":208_000,"end":212_800}},
                {"id":"s","recording_id":"x","recording_revision":1,"range":{"start":192_000,"end":212_800}},
                {"id":"v","recording_id":"r","recording_revision":2,"range":{"start":192_000,"end":208_000}}
            ])).unwrap());
            let mut foreign = edited_line();
            foreign.recording_id = "x".into();
            workspace.segments.set(vec![timed_line(), foreign]);
            let scan = render_review(&workspace, timed_line().range, false);
            assert_eq!(scan.matches("timeline-bar retained").count(), 1);
            assert_eq!(scan.matches("timeline-line").count(), 1);
            let failed = untrack(|| view! { <CorrectionQueue workspace/> }.to_html());
            assert!(failed.contains("교정 목록 다시 불러오기"));
            assert!(!failed.contains("교정 목록 열기"));
            assert!(!failed.contains("오류 1개"));
            workspace.review_loaded.set(true);
            let queue = untrack(|| view! { <CorrectionQueue workspace/> }.to_html());
            assert!(queue.contains("오류 1개"));
            assert!(!disabled(&queue, "교정 목록 열기"));
            workspace.quick.exit();
            workspace.segments.set(vec![timed_line()]);
            untrack(|| workspace.start(ReviewMode::Correction, &workspace.segments.get()));
            workspace.draft.set("아직 저장하지 않은 글".into());
            let html = untrack(|| view! { <ReviewPanel workspace/> }.to_html());
            let (_, after_spectrum) = html.split_once("timeline-spectrum").unwrap();
            let (transcript, errors) = after_spectrum.split_once("timeline-depth").unwrap();
            assert_eq!(transcript.matches("token-time").count(), 3);
            assert!(transcript.contains("금요일입니다."));
            assert!(transcript.contains("data-start=\"208000\""));
            assert!(!transcript.contains("아직 저장하지 않은 글"));
            assert_eq!(errors.matches("timeline-bar retained").count(), 1);
            assert!(errors.contains("data-start=\"208000\""));
            let (_, labels) = errors.split_once("표시한 오류 구간 ").unwrap();
            assert!(labels.contains("0:13.000 ~ 0:13.300"));
            assert!(!labels.contains("0:12.000 ~ 0:13.300"));
            assert!(!untrack(|| workspace.can_confirm_draft()));
        });
    }

    #[test]
    fn correction_keeps_the_later_selected_line_first_and_clips_earlier_words() {
        owner().with(|| {
            let html = render_timeline(edited_line(), vec![timed_line()], 208_000);
            let (_, rows) = html.split_once("aria-label=\"교정할 전사\"").unwrap();
            let (target, other) = rows
                .split_once("aria-label=\"같은 시간대의 전사\"")
                .unwrap();
            assert!(target.contains("잠깐만요, 목요일이요."));
            assert!(target.contains("line-time"));
            assert!(!target.contains("token-time"));
            assert!(target.contains("active-token"));
            assert_eq!(other.matches("token-time").count(), 2);
            assert!(!other.contains("다음 "));
            assert!(other.contains("left:0%;width:20%"));
            assert_eq!(other.matches("active-token").count(), 1);
            let current = other
                .split("</span>")
                .find(|span| span.contains("active-token"))
                .unwrap();
            assert!(current.contains("금요일입니다."));
            assert!(other.contains("data-sample=\"208000\""));
        });
    }

    #[test]
    fn correction_stops_highlighting_overlapping_text_at_the_end_of_the_selected_line() {
        owner().with(|| {
            for (at, count) in [(198_400, 1), (202_400, 2), (220_799, 2), (220_800, 0)] {
                let html = render_timeline(timed_line(), vec![edited_line()], at);
                assert_eq!(html.matches("active-token").count(), count, "{at}");
                assert!(html.contains(&format!("data-sample=\"{at}\"")));
                if at == 220_799 {
                    assert!(html.contains("--playhead-position:99.99"));
                } else if at == 220_800 {
                    assert!(html.contains("--playhead-position:100%"));
                }
            }
        });
    }

    #[test]
    fn correction_excludes_foreign_revisions_and_ranges_without_visible_speech() {
        owner().with(|| {
            let mut foreign = timed_line();
            foreign.recording_id = "other".into();
            let mut stale = timed_line();
            stale.recording_revision = 2;
            let mut touching = timed_line();
            touching.range.end = edited_line().range.start;
            touching.machine_timing = None;
            for context in [foreign, stale, touching, trailing_silence()] {
                let html = render_timeline(edited_line(), vec![context], 208_000);
                assert_eq!(html.matches("timeline-line").count(), 1);
                assert!(!html.contains("같은 시간대의 전사"));
            }
        });
    }

    fn reloaded_after_mark(lines: &[Segment], mark: &ErrorMark) -> Vec<Segment> {
        lines
            .iter()
            .cloned()
            .map(|mut line| {
                if line.recording_revision == mark.recording_revision
                    && overlaps(line.range, mark.range)
                {
                    line.verified = None;
                    line.revision += 1;
                    line.error_marked_text = Some(line.text.clone());
                }
                line
            })
            .collect()
    }

    #[test]
    fn a_reloaded_mark_lists_only_overlapping_lines_and_labels_a_sub_millisecond_overlap() {
        let line = |id: &str, text: &str, start, end| Segment {
            id: id.into(),
            machine_text: text.into(),
            machine_timing: None,
            text: text.into(),
            range: SampleRange { start, end },
            ..timed_line()
        };
        let lines: Vec<_> = [
            line("c", "앞 사람이 말을 마칩니다", 176_000, 208_000),
            timed_line(),
            edited_line(),
            line("d", "뒤 사람이 말을 시작합니다", 220_800, 240_000),
        ]
        .into_iter()
        .map(|mut line| {
            line.needs_correction = false;
            line
        })
        .collect();
        for (end, pending, label) in [
            (220_800, &["a", "b"][..], "0:13.000 ~ 0:13.800"),
            (220_810, &["a", "b", "d"][..], "0:13.000 ~ 0:13.8006250"),
        ] {
            owner().with(|| {
                untrack(|| {
                    let workspace = Workspace::editing();
                    workspace.open(RecordingInfo {
                        id: "r".into(),
                        name: "회의.wav".into(),
                        samples: 256_000,
                        revision: 1,
                        engine: "test".into(),
                        model: String::new(),
                        language: None,
                    });
                    workspace.busy.set(false);
                    let mark = ErrorMark {
                        id: "m".into(),
                        recording_id: "r".into(),
                        recording_revision: 1,
                        range: SampleRange {
                            start: 208_000,
                            end,
                        },
                        speaker: None,
                    };
                    workspace.segments.set(reloaded_after_mark(&lines, &mark));
                    workspace.marks.set(vec![mark]);
                    workspace.review_loaded.set(true);
                    let library = render_library(&workspace);
                    assert_eq!(library.matches("수정본 확인 필요").count(), pending.len());

                    let scan = render_review(
                        &workspace,
                        SampleRange {
                            start: 160_000,
                            end: 256_000,
                        },
                        false,
                    );
                    assert_eq!(scan.matches("timeline-bar retained").count(), 1);
                    assert!(scan.contains(&format!("data-start=\"208000\" data-end=\"{end}\"")));
                    assert!(scan.contains(&format!("저장한 오류 {label}\"")), "{scan}");
                    let queue = view! { <CorrectionQueue workspace/> }.to_html();
                    assert!(queue.contains("오류 1개"));
                    assert!(queue.contains(&format!("<span>{label}</span>")), "{queue}");

                    workspace.open_quick_correction();
                    let progress = view! { <CorrectionProgress workspace/> }.to_html();
                    for line in &lines {
                        assert_eq!(
                            progress.contains(&line.text),
                            pending.contains(&line.id.as_str()),
                            "{}",
                            line.id
                        );
                    }
                    for id in pending {
                        let target = workspace
                            .segments
                            .with(|all| all.iter().find(|line| line.id == *id).cloned())
                            .unwrap();
                        workspace.select_correction(&Frame::from(&target));
                        assert_eq!(workspace.current().as_ref(), Some(&target));
                        let panel = view! { <ReviewPanel workspace/> }.to_html();
                        let (_, errors) =
                            panel.split_once("aria-label=\"저장한 오류 구간\"").unwrap();
                        let (_, labels) = errors.split_once("표시한 오류 구간 ").unwrap();
                        let labels = labels.split_once("</p>").unwrap().0;
                        assert!(labels.ends_with(&format!(">{label}")), "{labels}");
                        assert_eq!(errors.matches("timeline-bar retained").count(), 1);
                    }
                });
            });
        }
    }

    #[test]
    fn a_speaker_mark_stays_under_that_speaker_and_leaves_the_overlapping_speaker_alone() {
        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                let first = Segment {
                    speaker: Some("A".into()),
                    ..timed_line()
                };
                let second = Segment {
                    speaker: Some("B".into()),
                    ..edited_line()
                };
                workspace.segments.set(vec![first.clone(), second.clone()]);
                workspace.marks.set(
                    serde_json::from_value(json!([{
                        "id":"m","recording_id":"r","recording_revision":1,
                        "range":{"start":208_000,"end":212_800},"speaker":{"named":"B"}
                    }]))
                    .unwrap(),
                );
                let scan = render_review(&workspace, first.range, false);
                let (_, rows) = scan.split_once("aria-label=\"화자 A · 전사\"").unwrap();
                let (above, below) = rows.split_once("aria-label=\"화자 B · 전사\"").unwrap();
                assert!(!above.contains("timeline-bar"));
                assert!(below.contains("aria-label=\"화자 B의 저장한 오류 구간\""));
                assert_eq!(below.matches("timeline-bar retained").count(), 1);
                workspace.review_loaded.set(true);
                let queue = view! { <CorrectionQueue workspace/> }.to_html();
                assert!(queue.contains("<span>화자 B · 0:13.000 ~ 0:13.300</span>"));

                workspace.quick.exit();
                workspace.start(ReviewMode::Correction, &workspace.segments.get());
                for (line, role, marked) in [
                    (&first, "화자 A · 교정할 전사", false),
                    (&second, "화자 B · 교정할 전사", true),
                ] {
                    workspace.select_correction(&Frame::from(line));
                    assert_eq!(workspace.current().as_ref(), Some(line));
                    let html = view! { <ReviewPanel workspace/> }.to_html();
                    assert!(html.contains(role));
                    assert_eq!(html.contains("표시한 오류 구간 "), marked);
                    assert!(html.contains("화자 B의 저장한 오류 구간"));
                }
            });
        });
    }

    #[test]
    fn different_speakers_never_share_a_row_even_when_they_take_turns() {
        owner().with(|| {
            let turn = |speaker: &str, start, end| Segment {
                id: format!("{speaker}{start}"),
                speaker: Some(speaker.into()),
                machine_timing: None,
                range: SampleRange { start, end },
                ..timed_line()
            };
            let context = vec![
                turn("B", 192_000, 200_000),
                turn("A", 200_000, 208_000),
                turn("B", 208_000, 220_800),
            ];
            let selected = turn("A", 192_000, 200_000);
            let html = render_timeline(
                Segment {
                    range: timed_line().range,
                    ..selected
                },
                context,
                192_000,
            );
            assert_eq!(html.matches("화자 A · 교정할 전사").count(), 1);
            assert_eq!(html.matches("화자 A · 같은 시간대의 전사").count(), 1);
            assert_eq!(html.matches("화자 B · 같은 시간대의 전사").count(), 1);
        });
    }

    #[test]
    fn correction_reuses_a_row_only_when_the_previous_line_has_ended() {
        owner().with(|| {
            let line = |text: &str, start, end| Segment {
                id: text.into(),
                machine_text: text.into(),
                machine_timing: None,
                text: text.into(),
                range: SampleRange { start, end },
                ..timed_line()
            };
            let context = vec![
                line("오후요", 202_400, 225_600),
                line("맞습니다", 198_400, 209_600),
                line("몇 시요", 188_000, 202_400),
            ];
            let html = render_timeline(timed_line(), context, 202_400);
            let rows: Vec<_> = html.split("aria-label=\"같은 시간대의 전사\"").collect();
            assert_eq!(rows.len(), 3);
            assert!(rows[0].contains("금요일입니다."));
            assert!(rows[1].contains("몇 시요"));
            assert!(rows[1].contains("오후요"));
            assert!(rows[2].contains("맞습니다"));
            assert_eq!(html.matches("active-token").count(), 3);
        });
    }
}
