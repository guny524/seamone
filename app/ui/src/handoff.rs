//! Panels for sending one recording from a phone and receiving it on a desktop.

use crate::api;
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    ipc::{AnswerHandoffArgs, EmptyArgs, HandoffArgs, StartHandoffArgs, TypedCommand, command},
    nearby::{Desktop, ReceiveStatus, ReceiveStep, SendStatus, SendStep, Visit},
    review::{RecordingInfo, SAMPLE_RATE},
};
use std::time::Duration;

/// The native side's latest status. A reply to a question asked before the last command is dropped.
struct Watched<S: 'static> {
    status: RwSignal<Option<S>>,
    asking: RwSignal<bool>,
    polling: RwSignal<bool>,
    version: RwSignal<u32>,
    error: RwSignal<String>,
}

impl<S> Clone for Watched<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for Watched<S> {}

impl<S: Clone + PartialEq + Send + Sync + 'static> Watched<S> {
    fn new() -> Self {
        Self {
            status: RwSignal::new(None),
            asking: RwSignal::new(false),
            polling: RwSignal::new(false),
            version: RwSignal::new(0),
            error: RwSignal::new(String::new()),
        }
    }

    /// Asks for the status now, and again while `moving` says that it can change by itself.
    fn follow<C>(self, moving: fn(&S) -> bool, seen: impl Fn(Option<S>, &S) + Copy + 'static)
    where
        C: TypedCommand<Args = EmptyArgs, Reply = Option<S>> + 'static,
    {
        self.poll::<C>(seen);
        if let Ok(timer) = set_interval_with_handle(
            move || {
                if self
                    .status
                    .with_untracked(|status| status.as_ref().is_some_and(moving))
                {
                    self.poll::<C>(seen);
                }
            },
            Duration::from_millis(250),
        ) {
            on_cleanup(move || timer.clear());
        }
    }

    fn poll<C>(self, seen: impl Fn(Option<S>, &S) + 'static)
    where
        C: TypedCommand<Args = EmptyArgs, Reply = Option<S>> + 'static,
    {
        if self.polling.get_untracked() || self.asking.get_untracked() {
            return;
        }
        self.polling.set(true);
        let version = self.version.get_untracked();
        spawn_local(async move {
            let reply = api::call_typed::<C>(EmptyArgs {}).await;
            self.polling.set(false);
            if version != self.version.get_untracked() {
                return;
            }
            match reply {
                Ok(status) => {
                    let before = self.status.get_untracked();
                    if before != status {
                        self.status.set(status.clone());
                        if let Some(status) = status {
                            seen(before, &status);
                        }
                    }
                }
                Err(error) => self.error.set(error),
            }
        });
    }

    fn ask<C>(self, args: C::Args, done: impl FnOnce(C::Reply) + 'static)
    where
        C: TypedCommand + 'static,
    {
        if self.asking.get_untracked() {
            return;
        }
        self.asking.set(true);
        self.version
            .update(|version| *version = version.wrapping_add(1));
        self.error.set(String::new());
        spawn_local(async move {
            match api::call_typed::<C>(args).await {
                Ok(reply) => done(reply),
                Err(error) => self.error.set(error),
            }
            self.asking.set(false);
        });
    }
}

fn percent(done: u64, total: u64) -> u64 {
    done.saturating_mul(100).checked_div(total).unwrap_or(0)
}

fn duration_label(samples: u64) -> String {
    let seconds = samples / SAMPLE_RATE;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[component]
fn Digits(code: String) -> impl IntoView {
    view! { <p class="handoff-code" aria-label="확인 번호">{code}</p> }
}

#[component]
fn Progress(label: &'static str, done: u64, total: u64) -> impl IntoView {
    let percent = percent(done, total);
    view! {
        <p>{format!("{label} {percent}%")}</p>
        <progress aria-label=label max="100" value=percent.to_string()></progress>
    }
}

/// One transfer from this phone. It outlives the transcript view that started it.
#[derive(Clone, Copy)]
pub(crate) struct Sending {
    watched: Watched<SendStatus>,
    searching: RwSignal<bool>,
    desktops: RwSignal<Option<Vec<Desktop>>>,
    title: RwSignal<String>,
}

impl Sending {
    pub(crate) fn new() -> Self {
        Self {
            watched: Watched::new(),
            searching: RwSignal::new(false),
            desktops: RwSignal::new(None),
            title: RwSignal::new(String::new()),
        }
    }

    pub(crate) fn follow(self) {
        self.watched
            .follow::<command::GetHandoffStatus>(|status| !status.step.is_over(), |_, _| ());
    }

    fn search(self) {
        if self.watched.asking.get_untracked() {
            return;
        }
        self.watched.status.set(None);
        self.desktops.set(None);
        self.searching.set(true);
        self.watched
            .ask::<command::FindDesktops>(EmptyArgs {}, move |found| {
                self.desktops.set(Some(found));
            });
    }

    fn start(self, desktop: String, recording: RecordingInfo) {
        let args = StartHandoffArgs {
            desktop_id: desktop,
            recording_id: recording.id,
            revision: recording.revision,
        };
        self.searching.set(false);
        self.watched
            .ask::<command::StartHandoff>(args, move |status| {
                self.desktops.set(None);
                self.title.set(recording.name);
                self.watched.status.set(Some(status));
            });
    }

    fn session(self) -> Option<HandoffArgs> {
        self.watched.status.with_untracked(|status| {
            status.as_ref().map(|status| HandoffArgs {
                session: status.session.clone(),
            })
        })
    }

    fn confirm(self) {
        if let Some(args) = self.session() {
            self.watched.ask::<command::ConfirmHandoff>(args, |()| ());
        }
    }

    fn cancel(self) {
        if let Some(args) = self.session() {
            self.watched.ask::<command::CancelHandoff>(args, |()| ());
        }
    }

    fn is_comparing(self) -> bool {
        self.watched.status.with(|status| {
            status
                .as_ref()
                .is_some_and(|status| matches!(status.step, SendStep::Comparing { .. }))
        })
    }

    fn can_cancel(self) -> bool {
        self.watched.status.with(|status| {
            status
                .as_ref()
                .is_some_and(|status| status.step.can_cancel())
        })
    }

    fn is_moving(self) -> bool {
        self.watched
            .status
            .with(|status| status.as_ref().is_some_and(|status| !status.step.is_over()))
    }
}

#[component]
pub(crate) fn SendPanel(
    sending: Sending,
    recording: Signal<Option<RecordingInfo>>,
) -> impl IntoView {
    let asking = sending.watched.asking;
    let searching = move || asking.get() && sending.searching.get();
    view! {
        <section class="handoff" aria-labelledby="send-heading">
            <h3 id="send-heading">"데스크톱으로 보내기"</h3>
            <p class="editor-help">"이 녹음의 음성과 글을 같은 네트워크의 데스크톱으로 직접 보냅니다. 오류 표시와 교정은 데스크톱에서 합니다."</p>
            <Show when=move || !sending.is_moving()>
                <button disabled=move || asking.get() || recording.with(Option::is_none)
                    on:click=move |_| sending.search()>
                    {move || if searching() { "데스크톱을 찾는 중" } else { "데스크톱 찾기" }}
                </button>
            </Show>
            <Show when=move || sending.desktops.with(Option::is_some)>
                <ul class="handoff-desktops" aria-label="찾은 데스크톱">
                    <For each=move || sending.desktops.get().unwrap_or_default() key=|desktop| desktop.id.clone()
                        children=move |desktop| {
                            let id = desktop.id.clone();
                            view! { <li><button disabled=move || asking.get() on:click=move |_| {
                                if let Some(recording) = recording.get_untracked() {
                                    sending.start(id.clone(), recording);
                                }
                            }>{desktop.name}" "<small>{desktop.id}</small></button></li> }
                        }/>
                </ul>
            </Show>
            <Show when=move || sending.desktops.with(|found| found.as_ref().is_some_and(Vec::is_empty))>
                <p>"받는 중인 데스크톱을 찾지 못했습니다. 데스크톱 앱에서 '휴대폰에서 받기'를 켜고 두 기기가 같은 네트워크에 있는지 확인한 뒤 다시 찾으세요."</p>
            </Show>
            <div aria-live="polite">{move || sending.watched.status.get().map(|status| view! {
                <p class="handoff-title">{sending.title.get()}</p>
                <SendProgress step=status.step/>
            })}</div>
            <Show when=move || sending.can_cancel()>
                <div class="toolbar">
                    <Show when=move || sending.is_comparing()>
                        <button class="primary" disabled=move || asking.get()
                            on:click=move |_| sending.confirm()>"번호가 같습니다"</button>
                    </Show>
                    <button disabled=move || asking.get() on:click=move |_| sending.cancel()>"보내기 취소"</button>
                </div>
            </Show>
            <Show when=move || sending.watched.error.with(|error| !error.is_empty())>
                <p class="error" role="alert">{move || sending.watched.error.get()}</p>
            </Show>
        </section>
    }
}

#[component]
fn SendProgress(step: SendStep) -> impl IntoView {
    match step {
        SendStep::Connecting => view! { <p>"데스크톱에 연결하는 중입니다."</p> }.into_any(),
        SendStep::Comparing { code } => view! {
            <p>"데스크톱 화면에 같은 번호가 보이는지 확인하세요."</p>
            <Digits code/>
        }
        .into_any(),
        SendStep::Waiting { code } => view! {
            <p>"데스크톱에서 받기를 누르면 보내기 시작합니다."</p>
            <Digits code/>
        }
        .into_any(),
        SendStep::Sending { sent, total } => {
            view! { <Progress label="보내는 중" done=sent total/> }.into_any()
        }
        SendStep::Saving => view! {
            <p>"데스크톱이 저장하는 중입니다. 이제 취소할 수 없습니다."</p>
        }
        .into_any(),
        SendStep::Saved => view! { <p>"데스크톱 보관함에 저장했습니다."</p> }.into_any(),
        SendStep::Declined => view! { <p>"데스크톱에서 받지 않기로 했습니다."</p> }.into_any(),
        SendStep::Cancelled => view! { <p>"보내기를 취소했습니다."</p> }.into_any(),
        SendStep::Failed { reason } => view! { <p class="error">{reason}</p> }.into_any(),
    }
}

/// Whether this desktop waits for phones, and the phone that is visiting.
#[derive(Clone, Copy)]
pub(crate) struct Receiving(Watched<ReceiveStatus>);

impl Receiving {
    pub(crate) fn new() -> Self {
        Self(Watched::new())
    }

    pub(crate) fn follow(self, on_saved: Callback<RecordingInfo>) {
        self.0.follow::<command::GetReceiveStatus>(
            |_| true,
            move |before: Option<ReceiveStatus>, now| {
                if let Some(recording) = newly_saved(before.as_ref(), now) {
                    on_saved.run(recording);
                }
            },
        );
    }

    fn start(self) {
        self.0
            .ask::<command::StartReceiving>(EmptyArgs {}, move |status| {
                self.0.status.set(Some(status));
            });
    }

    /// The desktop finishes a save it has begun before it stops, so this screen may hear of the
    /// recording only from the last status.
    fn stop(self, on_saved: Callback<RecordingInfo>) {
        let before = self.0.status.get_untracked();
        self.0
            .ask::<command::StopReceiving>(EmptyArgs {}, move |last| {
                self.0.status.set(None);
                if let Some(recording) = last.and_then(|last| newly_saved(before.as_ref(), &last)) {
                    on_saved.run(recording);
                }
            });
    }

    fn answer(self, accept: bool) {
        let session = self.0.status.with_untracked(|status| {
            let visit = status.as_ref()?.visit.as_ref()?;
            Some(visit.session.clone())
        });
        if let Some(session) = session {
            self.0
                .ask::<command::AnswerHandoff>(AnswerHandoffArgs { session, accept }, |()| ());
        }
    }

    fn is_on(self) -> bool {
        self.0.status.with(Option::is_some)
    }

    fn step_is(self, wanted: fn(&ReceiveStep) -> bool) -> bool {
        self.0.status.with(|status| {
            status
                .as_ref()
                .and_then(|status| status.visit.as_ref())
                .is_some_and(|visit| wanted(&visit.step))
        })
    }
}

/// The recording of a visit that this screen saw before it was saved.
fn newly_saved(before: Option<&ReceiveStatus>, now: &ReceiveStatus) -> Option<RecordingInfo> {
    let visit = now.visit.as_ref()?;
    let ReceiveStep::Saved { recording } = &visit.step else {
        return None;
    };
    let earlier = before?.visit.as_ref()?;
    (earlier.session == visit.session && !earlier.step.is_over()).then(|| recording.clone())
}

#[component]
pub(crate) fn ReceivePanel(
    receiving: Receiving,
    browsing: Signal<bool>,
    on_saved: Callback<RecordingInfo>,
) -> impl IntoView {
    let watched = receiving.0;
    let asking = watched.asking;
    view! {
        <Show when=move || browsing.get() || receiving.is_on()>
            <section class="handoff" aria-labelledby="receive-heading">
                <h2 id="receive-heading">"휴대폰에서 받기"</h2>
                <div class="toolbar">
                    <Show when=move || receiving.is_on() fallback=move || view! {
                        <button disabled=move || asking.get() on:click=move |_| receiving.start()>"받기 켜기"</button>
                    }>
                        <button disabled=move || asking.get() on:click=move |_| receiving.stop(on_saved)>"받기 끄기"</button>
                    </Show>
                </div>
                <div aria-live="polite">{move || match watched.status.get() {
                    None => view! { <p>"켜 두는 동안 같은 네트워크의 휴대폰이 이 데스크톱을 찾을 수 있습니다."</p> }.into_any(),
                    Some(ReceiveStatus { name, visit }) => view! {
                        <p>{format!("'{name}' 이름으로 휴대폰을 기다립니다.")}</p>
                        {visit.map(|visit| view! { <ReceiveProgress visit/> })}
                    }.into_any(),
                }}</div>
                <Show when=move || receiving.step_is(ReceiveStep::can_cancel)>
                    <div class="toolbar">
                        <Show when=move || receiving.step_is(|step| matches!(step, ReceiveStep::Offered { .. }))>
                            <button class="primary" disabled=move || asking.get()
                                on:click=move |_| receiving.answer(true)>"받기"</button>
                        </Show>
                        <button disabled=move || asking.get() on:click=move |_| receiving.answer(false)>
                            {move || if receiving.step_is(|step| matches!(step, ReceiveStep::Receiving { .. })) { "받기 취소" } else { "거절" }}
                        </button>
                    </div>
                </Show>
                <Show when=move || watched.error.with(|error| !error.is_empty())>
                    <p class="error" role="alert">{move || watched.error.get()}</p>
                </Show>
            </section>
        </Show>
    }
}

#[component]
fn ReceiveProgress(visit: Visit) -> impl IntoView {
    let detail = match visit.step {
        ReceiveStep::Comparing { code } => view! {
            <p>"휴대폰 화면에 같은 번호가 보이는지 확인하세요."</p>
            <Digits code/>
        }
        .into_any(),
        ReceiveStep::Offered {
            code,
            title,
            samples,
            lines,
        } => {
            let text = if lines == 0 {
                "글 없음".to_owned()
            } else {
                format!("글 {lines}줄")
            };
            view! {
                <p>"휴대폰 화면의 번호와 같을 때만 받으세요."</p>
                <Digits code/>
                <p class="handoff-title">{title}</p>
                <p>{duration_label(samples)}" · "{text}</p>
            }
            .into_any()
        }
        ReceiveStep::Receiving { received, total } => {
            view! { <Progress label="받는 중" done=received total/> }.into_any()
        }
        ReceiveStep::Saving => view! { <p>"보관함에 저장하는 중입니다."</p> }.into_any(),
        ReceiveStep::Saved { recording } => {
            view! { <p>{format!("{} · 보관함에 저장했습니다.", recording.name)}</p> }.into_any()
        }
        ReceiveStep::Declined => view! { <p>"받지 않았습니다."</p> }.into_any(),
        ReceiveStep::Cancelled => view! { <p>"받기를 취소했습니다."</p> }.into_any(),
        ReceiveStep::Failed { reason } => view! { <p class="error">{reason}</p> }.into_any(),
    };
    view! {
        <p><strong>{visit.sender}</strong></p>
        {detail}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visited(session: &str, step: ReceiveStep) -> ReceiveStatus {
        ReceiveStatus {
            name: "맥".into(),
            visit: Some(Visit {
                session: session.into(),
                sender: "휴대폰".into(),
                step,
            }),
        }
    }

    #[test]
    fn a_saved_recording_is_opened_once_and_not_again_after_a_reload() {
        let recording = RecordingInfo {
            id: "received".into(),
            name: "회의".into(),
            samples: 16_000,
            revision: 1,
            engine: "전달받은 전사".into(),
            model: String::new(),
            language: None,
        };
        let offered = visited(
            "now",
            ReceiveStep::Receiving {
                received: 1,
                total: 2,
            },
        );
        let saved = visited(
            "now",
            ReceiveStep::Saved {
                recording: recording.clone(),
            },
        );
        let saving = visited("now", ReceiveStep::Saving);
        for before in [&offered, &saving] {
            assert_eq!(newly_saved(Some(before), &saved), Some(recording.clone()));
        }
        assert_eq!(newly_saved(Some(&saved), &saved), None);
        assert_eq!(newly_saved(None, &saved), None);
        assert_eq!(newly_saved(Some(&saved), &offered), None);
    }

    #[test]
    fn progress_stays_within_a_whole_percentage() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(3, 3), 100);
        assert_eq!(duration_label(16_000 * 61), "1:01");
    }
}
