use crate::workspace::{Playback, Workspace};
use leptos::{prelude::*, task::spawn_local};
use seamone_core::playback::{Action, State, Status};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub struct Controls {
    playback: Playback,
    queue: RwSignal<Queue>,
    active: AtomicBool,
}

impl Controls {
    pub fn new(playback: Playback) -> Self {
        Self {
            playback,
            queue: RwSignal::new(Queue::new()),
            active: AtomicBool::new(true),
        }
    }

    pub fn playback(&self) -> &Playback {
        &self.playback
    }

    pub fn active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn observe(&self, state: State) {
        self.queue.update(|queue| queue.observe(state));
    }

    pub fn toggle(&self) -> Action {
        self.queue.with_untracked(Queue::toggle)
    }

    pub fn close(&self, stop: impl FnOnce(String)) {
        if self.active.swap(false, Ordering::Relaxed) {
            stop(self.playback.session.clone());
        }
    }

    fn enqueue(&self, action: Action) -> bool {
        self.active() && self.queue.try_update(|queue| queue.enqueue(action)) == Some(true)
    }

    pub fn callback(self: &Arc<Self>, workspace: &Workspace) -> Callback<Action> {
        let workspace = *workspace;
        let controls = Arc::clone(self);
        Callback::new(move |action| {
            if controls.enqueue(action) {
                let controls = Arc::clone(&controls);
                spawn_local(async move {
                    controls
                        .drain(
                            &workspace,
                            Workspace::control_playback,
                            Workspace::stop_session,
                        )
                        .await;
                });
            }
        })
    }

    async fn drain(
        &self,
        workspace: &Workspace,
        mut send: impl AsyncFnMut(&Playback, Action) -> Result<Status, String>,
        stop: impl FnOnce(String),
    ) {
        while self.active()
            && let Some(action) = self.queue.try_update(Queue::next).flatten()
        {
            let result = send(&self.playback, action).await;
            if !self.active() {
                if action == Action::Play {
                    stop(self.playback.session.clone());
                }
                return;
            }
            match result {
                Ok(status) if workspace.observe_playback(&self.playback, &status) => continue,
                Ok(_) => {}
                Err(error) => workspace.playback_error(&self.playback.ticket, error),
            }
            self.close(stop);
            return;
        }
    }
}

#[derive(Clone)]
struct Queue {
    commands: VecDeque<Action>,
    running: bool,
    desired: State,
    awaiting: Option<State>,
}

impl Queue {
    fn new() -> Self {
        Self {
            commands: VecDeque::new(),
            running: false,
            desired: State::Playing,
            awaiting: None,
        }
    }

    fn observe(&mut self, state: State) {
        if self.running {
            return;
        }
        if self.awaiting.is_none_or(|expected| expected == state)
            || matches!(state, State::Finished | State::Failed)
        {
            self.desired = state;
            self.awaiting = None;
        }
    }

    fn toggle(&self) -> Action {
        if self.desired == State::Playing {
            Action::Pause
        } else {
            Action::Play
        }
    }

    fn enqueue(&mut self, action: Action) -> bool {
        let expected = match action {
            Action::Play => Some(State::Playing),
            Action::Pause | Action::Stop => Some(State::Paused),
            Action::Seek { .. } => None,
        };
        if let Some(expected) = expected {
            self.desired = expected;
            self.awaiting = Some(expected);
        }
        self.commands.push_back(action);
        let start = !self.running;
        self.running = true;
        start
    }

    fn next(&mut self) -> Option<Action> {
        let action = self.commands.pop_front();
        if action.is_none() {
            self.running = false;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_view::owner;
    use seamone_core::review_flow::ReviewMode;
    use std::{
        cell::{Cell, RefCell},
        future::poll_fn,
        task::{Context, Poll, Waker},
    };

    fn start_line(workspace: &Workspace, session: &str) -> Playback {
        workspace.segments.set(vec![
            serde_json::from_value(serde_json::json!({
                "id":"s", "recording_id":"meeting", "recording_revision":1, "revision":1,
                "range":{"start":0,"end":16000}, "machine_text":"회의","text":"회의",
                "verdict":null,"needs_correction":true,"verified":null
            }))
            .unwrap(),
        ]);
        workspace.review_loaded.set(true);
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let ticket = workspace
            .flow
            .try_update(|flow| flow.play().unwrap())
            .unwrap();
        workspace.flow.update(|flow| assert!(flow.loaded(&ticket)));
        let playback = Playback {
            ticket,
            session: session.into(),
            wav: String::new(),
        };
        workspace.playback.set(Some(playback.clone()));
        playback
    }

    fn close_while_waiting(action: Action, fail: bool) {
        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                let controls = Controls::new(start_line(&workspace, "old"));
                let calls = RefCell::new(Vec::new());
                let stop = |session| calls.borrow_mut().push((session, Action::Stop));
                let released = Cell::new(false);
                let send = async |current: &Playback, command| {
                    calls.borrow_mut().push((current.session.clone(), command));
                    poll_fn(|_| {
                        if released.get() {
                            Poll::Ready(())
                        } else {
                            Poll::Pending
                        }
                    })
                    .await;
                    if fail {
                        Err("이전 재생 오류".into())
                    } else {
                        Ok(Status {
                            session: Some(current.session.clone()),
                            heard: true,
                            ..Status::default()
                        })
                    }
                };
                assert!(controls.enqueue(action));
                let mut context = Context::from_waker(Waker::noop());
                let mut task = std::pin::pin!(controls.drain(&workspace, send, stop));
                assert!(task.as_mut().poll(&mut context).is_pending());
                assert!(!controls.enqueue(Action::Play));
                workspace.exit();
                controls.close(stop);
                let mut expected = vec![
                    ("old".to_string(), action),
                    ("old".to_string(), Action::Stop),
                ];
                assert_eq!(*calls.borrow(), expected);
                let new = start_line(&workspace, "new");
                workspace.draft.set("새 교정문".into());
                released.set(true);
                assert!(task.as_mut().poll(&mut context).is_ready());
                if action == Action::Play {
                    expected.push(("old".to_string(), Action::Stop));
                }
                assert_eq!(*calls.borrow(), expected);
                assert_eq!(workspace.playback.get().unwrap().session, "new");
                assert_eq!(workspace.draft.get(), "새 교정문");
                assert_eq!(workspace.error.get(), "");
                assert!(workspace.proof.get().is_none());
                assert!(!workspace.can_confirm_draft());
                assert!(workspace.observe_playback(
                    &new,
                    &Status {
                        session: Some(new.session.clone()),
                        heard: true,
                        ..Status::default()
                    }
                ));
                assert_eq!(workspace.proof.get().as_deref(), Some("new"));
                assert!(workspace.can_confirm_draft());
            });
        });
    }

    #[test]
    fn closing_does_not_wait_for_pause_or_seek_before_stopping() {
        for action in [Action::Pause, Action::Seek { at: 3_200 }] {
            for fail in [false, true] {
                close_while_waiting(action, fail);
            }
        }
    }

    #[test]
    fn closing_during_resume_stops_immediately_and_again_when_resume_returns() {
        for fail in [false, true] {
            close_while_waiting(Action::Play, fail);
        }
    }

    #[test]
    fn closing_before_dispatch_drops_the_queue_and_only_stops_once() {
        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                let controls = Controls::new(start_line(&workspace, "old"));
                assert!(controls.enqueue(Action::Play));
                let stopped = RefCell::new(Vec::new());
                let stop = |session| stopped.borrow_mut().push(session);
                let mut task =
                    std::pin::pin!(controls.drain(&workspace, async |_, _| unreachable!(), stop));
                controls.close(stop);
                assert!(!controls.enqueue(Action::Pause));
                assert!(
                    task.as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_ready()
                );
                controls.close(stop);
                assert_eq!(*stopped.borrow(), ["old"]);
            });
        });
    }

    #[test]
    fn live_controls_run_in_order_and_an_error_stops_the_remaining_commands() {
        owner().with(|| {
            untrack(|| {
                let workspace = Workspace::editing();
                let controls = Controls::new(start_line(&workspace, "active"));
                let commands = [Action::Pause, Action::Seek { at: 3_200 }, Action::Play];
                for (index, action) in commands.into_iter().enumerate() {
                    assert_eq!(controls.enqueue(action), index == 0);
                }
                let calls = RefCell::new(Vec::new());
                let send = async |current: &Playback, action| {
                    calls.borrow_mut().push((current.session.clone(), action));
                    if matches!(action, Action::Seek { .. }) {
                        return Err("위치 이동 실패".into());
                    }
                    Ok(Status {
                        session: Some(current.session.clone()),
                        ..Status::default()
                    })
                };
                assert!(
                    std::pin::pin!(controls.drain(&workspace, send, |session| {
                        calls.borrow_mut().push((session, Action::Stop));
                    }))
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_ready()
                );
                assert_eq!(
                    *calls.borrow(),
                    [
                        ("active".into(), Action::Pause),
                        ("active".into(), Action::Seek { at: 3_200 }),
                        ("active".into(), Action::Stop),
                    ]
                );
                assert_eq!(workspace.error.get(), "위치 이동 실패");
                assert!(workspace.playback.get().is_none());
                assert!(!controls.active());
            });
        });
    }

    #[test]
    fn controls_wait_for_the_previous_reply_and_toggles_use_the_last_intent() {
        let mut queue = Queue::new();
        let pause = queue.toggle();
        assert_eq!(pause, Action::Pause);
        assert!(queue.enqueue(pause));
        assert_eq!(queue.next(), Some(Action::Pause));
        queue.observe(State::Playing);
        let play = queue.toggle();
        assert_eq!(play, Action::Play);
        assert!(!queue.enqueue(play));
        assert!(!queue.enqueue(Action::Seek { at: 12_000 }));
        assert!(!queue.enqueue(Action::Stop));
        assert_eq!(queue.next(), Some(Action::Play));
        assert_eq!(queue.next(), Some(Action::Seek { at: 12_000 }));
        assert_eq!(queue.next(), Some(Action::Stop));
        assert_eq!(queue.next(), None);
        queue.observe(State::Playing);
        assert_eq!(queue.toggle(), Action::Play);
        queue.observe(State::Paused);
        assert_eq!(queue.toggle(), Action::Play);
        assert!(queue.enqueue(Action::Play));
    }
}
