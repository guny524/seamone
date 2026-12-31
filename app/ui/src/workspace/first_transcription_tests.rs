use super::*;
use crate::test_view::owner;
use seamone_core::model::Download;
use serde_json::json;

fn scenario(test: impl FnOnce()) {
    owner().with(|| untrack(test));
}

fn recording(id: &str, engine: &str) -> RecordingInfo {
    RecordingInfo {
        id: id.into(),
        name: format!("{id}.wav"),
        samples: 16_000,
        revision: 1,
        engine: engine.into(),
        model: String::new(),
        language: None,
    }
}

fn library(info: RecordingInfo, inference_available: bool) -> LibraryPage {
    LibraryPage {
        summaries: std::collections::BTreeMap::new(),
        recordings: vec![info],
        info_seen: true,
        pending_training: 0,
        retry_training: 0,
        inference_available,
    }
}

fn line() -> Segment {
    serde_json::from_value(json!({
        "id":"s", "recording_id":"meeting","recording_revision":1,"revision":1,
        "range":{"start":0,"end":16000},"machine_text":"회의","text":"회의",
        "verdict":null,"needs_correction":false,"verified":null
    }))
    .unwrap()
}

fn opened_before_model_status(info: &RecordingInfo, segments: Vec<Segment>) -> Workspace {
    let workspace = Workspace::editing();
    workspace.receive_library(0, Ok(library(info.clone(), true)));
    workspace.open(info.clone());
    workspace.receive_review_data(workspace.navigation.get_untracked(), Ok((segments, vec![])));
    workspace
}

fn opened(info: &RecordingInfo, segments: Vec<Segment>) -> Workspace {
    let workspace = opened_before_model_status(info, segments);
    workspace.model.receive(Ok(Download::Ready), None);
    workspace
}

#[test]
fn transcription_waits_until_the_host_reports_a_ready_model() {
    scenario(|| {
        let info = recording("meeting", AWAITING_TRANSCRIPTION);
        let workspace = opened_before_model_status(&info, vec![]);
        assert!(!workspace.can_transcribe());
        workspace.model.receive(Ok(Download::Ready), None);
        assert!(workspace.can_transcribe());
        workspace.model.receive(
            Ok(Download::Downloading {
                received: 1,
                total: 2,
            }),
            None,
        );
        assert!(!workspace.can_transcribe());
        workspace.transcribe();
        assert!(!workspace.busy.get());
        workspace.model.receive(Ok(Download::Ready), None);
        assert!(workspace.can_transcribe());
    });
}

#[test]
fn model_download_states_preserve_the_same_retry_target() {
    scenario(|| {
        let info = recording("meeting", AWAITING_TRANSCRIPTION);
        let workspace = opened(&info, vec![]);
        assert!(workspace.can_transcribe());
        workspace.transcribe();
        workspace.receive_transcription(
            workspace.navigation.get(),
            info.clone(),
            Err("모델이 없습니다".into()),
        );
        assert_eq!(workspace.error.get(), "모델이 없습니다");
        assert!(workspace.can_transcribe());
        for state in [
            Download::Failed {
                received: 0,
                total: 2,
                reason: "끊김".into(),
            },
            Download::Downloading {
                received: 1,
                total: 2,
            },
            Download::Ready,
        ] {
            let ready = state == Download::Ready;
            workspace.model.receive(Ok(state), None);
            assert_eq!(workspace.can_transcribe(), ready);
            assert_eq!(workspace.error.get(), "모델이 없습니다");
            assert_eq!(workspace.selected_recording().as_ref(), Some(&info));
            assert!(matches!(
                workspace.transcription.get(),
                TranscriptionState::Failed
            ));
        }
        workspace.transcribe();
        let navigation = workspace.navigation.get();
        let on_saved = workspace.after_microphone_save();
        on_saved(recording("mic", AWAITING_TRANSCRIPTION));
        workspace.open(recording("mic", AWAITING_TRANSCRIPTION));
        workspace.transcribe();
        assert_eq!(workspace.navigation.get(), navigation);
        assert!(workspace.is_selected("meeting"));
        assert!(matches!(
            workspace.transcription.get(),
            TranscriptionState::Running
        ));
        workspace.receive_transcription(navigation, info, Ok(vec![line()]));
        assert_eq!(workspace.segments.get(), [line()]);
        assert!(workspace.can_use_transcript());
        assert_eq!(workspace.saved_recording.get().unwrap().id, "mic");
        workspace.transcribe();
        assert!(!workspace.busy.get());
    });
}

#[test]
fn a_late_microphone_save_keeps_the_transcription_error_and_retry_target() {
    scenario(|| {
        let info = recording("meeting", AWAITING_TRANSCRIPTION);
        let workspace = opened(&info, vec![]);
        let on_saved = workspace.after_microphone_save();
        workspace.transcribe();
        workspace.receive_transcription(
            workspace.navigation.get(),
            info.clone(),
            Err("모델이 없습니다".into()),
        );
        on_saved(recording("mic", AWAITING_TRANSCRIPTION));
        assert_eq!(workspace.error.get(), "모델이 없습니다");
        assert_eq!(workspace.selected_recording(), Some(info));
        assert!(workspace.can_transcribe());
        assert_eq!(workspace.saved_recording.get().unwrap().id, "mic");
    });
}

#[test]
fn microphone_auto_open_yields_to_a_later_selection() {
    scenario(|| {
        let workspace = Workspace::editing();
        let source = recording("original", AWAITING_TRANSCRIPTION);
        workspace.receive_library(0, Ok(library(source.clone(), true)));
        let on_saved = workspace.after_microphone_save();
        let mic = recording("mic", AWAITING_TRANSCRIPTION);
        on_saved(mic.clone());
        assert_eq!(workspace.selected_recording(), Some(mic));
        workspace.receive_review_data(workspace.navigation.get(), Ok((vec![], vec![])));
        let on_saved = workspace.after_microphone_save();
        workspace.open(source.clone());
        workspace.receive_review_data(workspace.navigation.get(), Ok((vec![], vec![])));
        on_saved(recording("second", AWAITING_TRANSCRIPTION));
        assert_eq!(workspace.selected_recording(), Some(source));
        assert_eq!(workspace.saved_recording.get().unwrap().id, "second");
    });
}

#[test]
fn leaving_review_before_a_microphone_reply_keeps_the_reviewed_recording() {
    scenario(|| {
        for mode in [
            ReviewMode::Browse,
            ReviewMode::Binary,
            ReviewMode::Correction,
        ] {
            let source = recording("meeting", "test");
            let mut segment = line();
            segment.needs_correction = mode == ReviewMode::Correction;
            let workspace = opened(&source, vec![segment.clone()]);
            let on_saved = workspace.after_microphone_save();
            workspace.start(mode, std::slice::from_ref(&segment));
            assert_eq!(workspace.current(), Some(segment.clone()));
            if mode != ReviewMode::Browse {
                workspace.skip();
                assert_eq!(
                    workspace.status.get(),
                    "이 조각은 판정하지 않고 남겼습니다."
                );
            }
            let message = workspace.status.get();
            workspace.exit();
            on_saved(recording("mic", AWAITING_TRANSCRIPTION));
            assert_eq!(workspace.selected_recording(), Some(source));
            assert_eq!(workspace.status.get(), message);
            assert_eq!(workspace.segments.get(), [segment]);
            assert_eq!(workspace.saved_recording.get().unwrap().id, "mic");
            assert!(workspace.can_use_transcript());
        }
    });
}

#[test]
fn a_late_microphone_reply_preserves_a_successful_first_transcription() {
    scenario(|| {
        let info = recording("meeting", AWAITING_TRANSCRIPTION);
        let workspace = opened(&info, vec![]);
        let on_saved = workspace.after_microphone_save();
        workspace.transcribe();
        workspace.receive_transcription(workspace.navigation.get(), info, Ok(vec![line()]));
        on_saved(recording("mic", AWAITING_TRANSCRIPTION));
        assert!(workspace.is_selected("meeting"));
        assert_eq!(workspace.segments.get(), [line()]);
        assert!(workspace.status.get().contains("받아쓰기를 마쳤습니다"));
        assert!(!workspace.can_transcribe());
    });
}

#[test]
fn an_open_recording_keeps_its_identity_without_a_library_page_or_notice() {
    scenario(|| {
        let workspace = Workspace::editing();
        let info = recording("meeting", AWAITING_TRANSCRIPTION);
        workspace.open_ingested(info.clone());
        workspace.receive_review_data(workspace.navigation.get(), Ok((vec![], vec![])));
        workspace.receive_library(
            workspace.library_request.get(),
            Err("보관함 조회 실패".into()),
        );
        workspace.remember_saved(recording("mic", AWAITING_TRANSCRIPTION));
        assert_eq!(workspace.selected_recording(), Some(info.clone()));
        workspace.saved_recording.set(None);
        assert_eq!(workspace.selected_recording(), Some(info));
        assert!(!workspace.can_transcribe());
        let refreshed = recording("meeting", "test");
        workspace.receive_library(
            workspace.library_request.get(),
            Ok(library(refreshed.clone(), true)),
        );
        workspace.refresh();
        workspace.receive_library(
            workspace.library_request.get(),
            Ok(library(recording("mic", AWAITING_TRANSCRIPTION), true)),
        );
        assert_eq!(workspace.selected_recording(), Some(refreshed));
        assert!(!workspace.can_transcribe());
    });
}

#[test]
fn empty_success_survives_failed_refresh_and_switching_recordings() {
    scenario(|| {
        let info = recording("meeting", AWAITING_TRANSCRIPTION);
        let workspace = opened(&info, vec![]);
        workspace.transcribe();
        workspace.receive_transcription(workspace.navigation.get(), info.clone(), Ok(vec![]));
        workspace.receive_library(
            workspace.library_request.get(),
            Err("목록 조회 실패".into()),
        );
        workspace.remember_saved(recording("mic", AWAITING_TRANSCRIPTION));
        workspace.open(recording("mic", AWAITING_TRANSCRIPTION));
        workspace.receive_review_data(workspace.navigation.get(), Ok((vec![], vec![])));
        assert!(workspace.can_transcribe());
        workspace.open(info.clone());
        workspace.receive_review_data(workspace.navigation.get(), Ok((vec![], vec![])));
        assert!(workspace.completed_before_refresh(&info));
        assert!(workspace.has_transcription());
        assert!(!workspace.can_transcribe());
        assert!(!workspace.can_use_transcript());
        workspace.start_quick();
        assert!(workspace.quick.recording.get().is_none());
        let mut updated = info.clone();
        updated.revision += 1;
        assert!(!workspace.completed_before_refresh(&updated));
        workspace.receive_library(
            workspace.library_request.get(),
            Ok(library(recording("meeting", "test"), true)),
        );
        assert!(workspace.has_transcription());
        assert!(!workspace.completed_before_refresh(&info));
        assert!(!workspace.can_transcribe());
    });
}

#[test]
fn an_old_library_reply_cannot_replace_recovery_or_reopen_the_intro() {
    scenario(|| {
        let workspace = Workspace::editing();
        workspace.model.receive(Ok(Download::Ready), None);
        workspace.refresh();
        let first = workspace.library_request.get();
        let info = recording("meeting", AWAITING_TRANSCRIPTION);
        workspace.open_ingested(info.clone());
        workspace.receive_review_data(workspace.navigation.get(), Ok((vec![], vec![])));
        workspace.receive_library(workspace.library_request.get(), Err("조회 실패".into()));
        assert!(matches!(
            workspace.library_state.get(),
            LibraryState::Failed(_)
        ));
        assert!(!workspace.can_transcribe());
        workspace.refresh();
        workspace.receive_library(
            workspace.library_request.get(),
            Ok(library(info.clone(), true)),
        );
        let mut old = library(recording("old", "test"), false);
        old.info_seen = false;
        workspace.receive_library(first, Ok(old));
        assert!(matches!(workspace.library_state.get(), LibraryState::Ready));
        assert!(!workspace.show_info.get());
        assert_eq!(workspace.selected_recording(), Some(info));
        assert!(workspace.can_transcribe());
    });
}

#[test]
fn a_failed_mark_reload_cannot_open_an_outdated_correction_queue() {
    scenario(|| {
        let info = recording("meeting", "test");
        let mut pending = line();
        pending.needs_correction = true;
        let mark = ErrorMark {
            id: "mark".into(),
            recording_id: info.id.clone(),
            recording_revision: info.revision,
            range: pending.range,
            speaker: None,
        };
        let workspace = opened(&info, vec![pending.clone()]);
        workspace.quick.recording.set(Some(info.clone()));
        workspace.marks.set(vec![mark.clone()]);
        workspace.refresh_quick_results();
        workspace.receive_review_data(
            workspace.navigation.get(),
            Err("오류 표시 조회 실패".into()),
        );
        workspace.open_quick_correction();
        assert_eq!(workspace.quick.recording.get(), Some(info));
        assert_eq!(workspace.error.get(), "오류 표시 조회 실패");
        assert!(workspace.current().is_none());

        pending.revision += 1;
        pending.text = "최신 수정본".into();
        workspace.refresh_quick_results();
        workspace.receive_review_data(
            workspace.navigation.get(),
            Ok((vec![pending.clone()], vec![mark])),
        );
        assert_eq!(workspace.error.get(), "");
        workspace.open_quick_correction();
        assert!(workspace.quick.recording.get().is_none());
        assert_eq!(workspace.current(), Some(pending));
    });
}

#[test]
fn a_failed_reload_keeps_the_saved_copy_read_only_until_both_lists_arrive() {
    scenario(|| {
        let info = recording("meeting", "test");
        let mut corrected = line();
        corrected.revision += 1;
        corrected.text = "고친 회의".into();
        corrected.needs_correction = true;
        let workspace = opened(&info, vec![corrected.clone()]);
        workspace.open(info.clone());
        let navigation = workspace.navigation.get();
        workspace.receive_review_data(navigation, Err("오류 표시 조회 실패".into()));
        assert!(!workspace.can_transcribe());
        assert!(!workspace.can_use_transcript());
        assert_eq!(workspace.segments.get(), [corrected.clone()]);
        workspace.start(ReviewMode::Correction, std::slice::from_ref(&corrected));
        assert!(workspace.current().is_none());
        assert_eq!(workspace.error.get(), "오류 표시 조회 실패");
        workspace.open(info);
        workspace.receive_review_data(navigation, Ok((vec![], vec![])));
        assert!(workspace.busy.get());
        assert_eq!(workspace.segments.get(), [corrected.clone()]);
        workspace.receive_review_data(
            workspace.navigation.get(),
            Ok((vec![corrected.clone()], vec![])),
        );
        assert_eq!(workspace.segments.get(), [corrected]);
        assert!(workspace.can_use_transcript());
        assert_eq!(workspace.error.get(), "");
        workspace.transcribe();
        assert!(!workspace.busy.get());
    });
}

#[test]
fn saving_text_blocks_duplicate_requests_and_reports_cancellation() {
    scenario(|| {
        let workspace = opened(&recording("meeting", "test"), vec![line()]);
        let on_saved = workspace.after_microphone_save();
        workspace.export(false);
        let navigation = workspace.navigation.get();
        assert!(workspace.busy.get());
        workspace.export(true);
        workspace.open(recording("other", "test"));
        on_saved(recording("mic", AWAITING_TRANSCRIPTION));
        assert_eq!(workspace.navigation.get(), navigation);
        assert!(workspace.is_selected("meeting"));
        assert!(!workspace.can_use_transcript());
        workspace.receive_export(navigation, Ok(TextExport::FileSaved(false)));
        assert!(workspace.can_use_transcript());
        assert_eq!(workspace.status.get(), "텍스트 파일 저장을 취소했습니다.");
        assert_eq!(workspace.error.get(), "");
        assert_eq!(workspace.segments.get(), [line()]);
    });
}

fn correction() -> Segment {
    Segment {
        needs_correction: true,
        ..line()
    }
}

fn ready(future: impl Future<Output = ()>) {
    use std::task::{Context, Waker};
    let mut context = Context::from_waker(Waker::noop());
    assert!(
        std::pin::pin!(future)
            .as_mut()
            .poll(&mut context)
            .is_ready()
    );
}

fn playback_reply(ticket: &Ticket, session: &str) -> PlaybackReply {
    PlaybackReply {
        segment_id: ticket.frame.id.clone(),
        revision: ticket.frame.revision,
        session: session.into(),
        wav_base64: "fixture".into(),
    }
}

#[test]
fn reopening_the_same_line_before_preparation_returns_only_stops_the_old_session() {
    scenario(|| {
        let workspace = opened(&recording("meeting", "test"), vec![correction()]);
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let old = workspace.begin_playback().unwrap();
        let reply = playback_reply(&old, "old");
        workspace.exit();
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        assert_eq!(
            workspace.flow.with(|flow| flow.frame().cloned()),
            Some(old.frame.clone())
        );
        assert!(workspace.begin_playback().is_none());
        let mut actions = Vec::new();
        ready(workspace.receive_playback(old, Ok(reply), async |command| {
            assert_eq!(command.session, "old");
            assert!(workspace.begin_playback().is_none());
            actions.push(command.action);
            Ok(Status::default())
        }));
        assert_eq!(actions, [PlaybackAction::Stop]);
        assert!(workspace.playback.get().is_none());
        assert!(workspace.proof.get().is_none());
        assert!(!workspace.can_confirm_draft());

        let new = workspace.begin_playback().unwrap();
        let reply = playback_reply(&new, "new");
        ready(workspace.receive_playback(new, Ok(reply), async |command| {
            assert_eq!(command.session, "new");
            assert_eq!(command.action, PlaybackAction::Play);
            Ok(Status::default())
        }));
        let active = workspace.playback.get().unwrap();
        assert!(!workspace.can_confirm_draft());
        let heard = Status {
            session: Some("new".into()),
            heard: true,
            ..Status::default()
        };
        assert!(workspace.observe_playback(&active, &heard));
        assert!(workspace.can_confirm_draft());
        assert_eq!(workspace.proof.get().as_deref(), Some("new"));
    });
}

#[test]
fn preparing_a_line_cannot_replace_a_new_quick_review_session() {
    scenario(|| {
        let workspace = opened(&recording("meeting", "test"), vec![correction()]);
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let old = workspace.begin_playback().unwrap();
        let reply = playback_reply(&old, "old");
        workspace.exit();
        workspace.start_quick();
        assert!(workspace.quick.recording.get().is_none());
        assert!(workspace.can_use_transcript());
        ready(workspace.receive_playback(old, Ok(reply), async |command| {
            assert_eq!(command.action, PlaybackAction::Stop);
            workspace.start_quick();
            assert!(workspace.quick.recording.get().is_none());
            Ok(Status::default())
        }));
        workspace.start_quick();
        assert!(workspace.quick.recording.get().is_some());
    });
}

fn leave_while_starting(leave: fn(Workspace)) {
    scenario(|| {
        let next = Segment {
            id: "second".into(),
            ..correction()
        };
        let mut workspace = opened(&recording("meeting", "test"), vec![correction(), next]);
        let calls = RwSignal::new(Vec::new());
        workspace.stop_starting = Callback::new(move |session| {
            calls.update(|log| log.push((session, PlaybackAction::Stop)));
        });
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let ticket = workspace.begin_playback().unwrap();
        let reply = playback_reply(&ticket, "old");
        ready(
            workspace.receive_playback(ticket, Ok(reply), async |command| {
                calls.update(|log| log.push((command.session, command.action)));
                if command.action == PlaybackAction::Play {
                    leave(workspace);
                    assert_eq!(
                        calls.get(),
                        [
                            ("old".to_string(), PlaybackAction::Play),
                            ("old".to_string(), PlaybackAction::Stop),
                        ]
                    );
                    if workspace.current().is_none() {
                        workspace.start(ReviewMode::Correction, &workspace.segments.get());
                    } else {
                        assert_eq!(workspace.current().unwrap().id, "second");
                    }
                    workspace.draft.set("새 초안".into());
                }
                assert!(workspace.begin_playback().is_none());
                assert!(workspace.quick_recording().is_none());
                Ok(Status::default())
            }),
        );
        assert_eq!(
            calls.get(),
            [
                ("old".to_string(), PlaybackAction::Play),
                ("old".to_string(), PlaybackAction::Stop),
                ("old".to_string(), PlaybackAction::Stop),
            ]
        );
        assert_eq!(workspace.draft.get(), "새 초안");
        assert!(!workspace.can_confirm_draft());
        assert!(workspace.playback.get().is_none());
        assert!(workspace.begin_playback().is_some());
    });
}

#[test]
fn closing_during_the_first_play_requests_stop_before_the_reply() {
    leave_while_starting(Workspace::exit);
}

#[test]
fn skipping_during_the_first_play_requests_stop_before_the_reply() {
    leave_while_starting(Workspace::skip);
}

#[test]
fn exiting_during_play_stops_the_old_session_and_preserves_the_new_draft() {
    for fail in [false, true] {
        scenario(|| {
            let workspace = opened(&recording("meeting", "test"), vec![correction()]);
            workspace.start(ReviewMode::Correction, &workspace.segments.get());
            let old = workspace.begin_playback().unwrap();
            let reply = playback_reply(&old, "old");
            let mut actions = Vec::new();
            ready(workspace.receive_playback(old, Ok(reply), async |command| {
                assert_eq!(command.session, "old");
                if command.action == PlaybackAction::Play {
                    workspace.exit();
                    workspace.start(ReviewMode::Correction, &workspace.segments.get());
                    workspace.draft.set("다시 쓴 회의".into());
                }
                actions.push(command.action);
                assert!(workspace.begin_playback().is_none());
                if fail {
                    Err("지난 요청 오류".into())
                } else {
                    Ok(Status::default())
                }
            }));
            assert_eq!(actions, [PlaybackAction::Play, PlaybackAction::Stop]);
            assert_eq!(workspace.draft.get(), "다시 쓴 회의");
            assert_eq!(workspace.error.get(), "");
            assert!(workspace.playback.get().is_none());
            assert!(workspace.proof.get().is_none());
            assert!(!workspace.can_confirm_draft());
            assert!(workspace.begin_playback().is_some());
        });
    }
}

#[test]
fn failed_preparation_and_play_allow_retry_without_unlocking_confirmation() {
    scenario(|| {
        let workspace = opened(&recording("meeting", "test"), vec![correction()]);
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let first = workspace.begin_playback().unwrap();
        ready(workspace.receive_playback(first, Err("준비 실패".into()), async |_| unreachable!()));
        assert_eq!(workspace.error.get(), "준비 실패");
        let retry = workspace.begin_playback().unwrap();
        let reply = playback_reply(&retry, "retry");
        let mut actions = Vec::new();
        ready(
            workspace.receive_playback(retry, Ok(reply), async |command| {
                actions.push(command.action);
                Err("재생 실패".into())
            }),
        );
        assert_eq!(actions, [PlaybackAction::Play, PlaybackAction::Stop]);
        assert_eq!(workspace.error.get(), "재생 실패");
        assert!(!workspace.can_confirm_draft());
        assert!(workspace.begin_playback().is_some());
        assert_eq!(workspace.error.get(), "");
    });
}

fn save_draft(workspace: &Workspace, text: &str) -> (ReviewSave, Segment) {
    workspace.draft.set(text.to_owned());
    prepare_write(
        workspace,
        Action::SaveDraft {
            text: text.to_owned(),
        },
    )
}

fn prepare_write(workspace: &Workspace, action: Action) -> (ReviewSave, Segment) {
    let current = workspace.current().unwrap();
    let write = workspace.begin_review_save(&action).unwrap();
    let saved = current
        .apply(
            &Request {
                event_id: format!("edit-{}", current.id),
                segment_id: current.id.clone(),
                expected_revision: current.revision,
                action,
            },
            16_000,
        )
        .unwrap();
    (write, saved)
}

#[test]
fn reopening_correction_before_the_save_reply_never_leaves_a_missing_line() {
    scenario(|| {
        let info = recording("meeting", "test");
        let workspace = opened(&info, vec![correction()]);
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let (write, saved) = save_draft(&workspace, "저장한 회의");
        workspace.exit();
        assert!(workspace.saving_selected_review());
        assert!(!workspace.can_use_transcript());
        let before = workspace.navigation.get();
        workspace.open(info);
        workspace.start_quick();
        workspace.export(true);
        workspace.export(false);
        workspace.start(ReviewMode::Browse, &workspace.segments.get());
        workspace.start(ReviewMode::Binary, &workspace.segments.get());
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        assert_eq!(workspace.navigation.get(), before);
        assert!(!workspace.busy.get());
        assert!(workspace.quick.recording.get().is_none());
        assert_eq!(workspace.flow.with(ReviewFlow::mode), ReviewMode::Browse);
        workspace.receive_review_save(write, Ok(saved.clone()));
        assert_eq!(workspace.segments.get(), std::slice::from_ref(&saved));
        assert_eq!(
            workspace.flow.with(|flow| flow.frame().cloned()),
            workspace.current().as_ref().map(Frame::from),
            "the list must not point to a revision which no longer exists"
        );
        assert_eq!(workspace.flow.with(ReviewFlow::mode), ReviewMode::Browse);
        assert!(workspace.can_use_transcript());
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        assert_eq!(workspace.current(), Some(saved));
        assert_eq!(workspace.draft.get(), "저장한 회의");
        assert!(!workspace.can_confirm_draft());
    });
}

#[test]
fn an_exited_save_only_blocks_its_recording_and_does_not_change_another_save() {
    scenario(|| {
        for (finish_first, fail) in [(true, true), (true, false), (false, true), (false, false)] {
            let first = recording("meeting", "test");
            let workspace = opened(&first, vec![correction()]);
            workspace.start(ReviewMode::Correction, &workspace.segments.get());
            let (a, saved_a) = save_draft(&workspace, "첫 녹음");
            workspace.exit();
            workspace.open(recording("other", "test"));
            let other = Segment {
                recording_id: "other".into(),
                id: "other-line".into(),
                ..correction()
            };
            workspace.receive_review_data(
                workspace.navigation.get(),
                Ok((vec![other.clone()], vec![])),
            );
            assert!(workspace.can_use_transcript());
            workspace.open(first.clone());
            assert!(workspace.is_selected("other"));
            workspace.start(ReviewMode::Correction, &workspace.segments.get());
            let (b, saved_b) = save_draft(&workspace, "두 번째 녹음");
            assert!(workspace.saving_review(&first.id));
            assert!(workspace.saving_selected_review());
            let result = if fail {
                Err("첫 녹음 저장 실패".into())
            } else {
                Ok(saved_a)
            };
            if finish_first {
                workspace.receive_review_save(a, result);
                assert!(workspace.saving_selected_review());
                assert!(workspace.flow.with(ReviewFlow::busy));
                assert_eq!(workspace.current(), Some(other));
                workspace.receive_review_save(b, Ok(saved_b.clone()));
            } else {
                workspace.receive_review_save(b, Ok(saved_b.clone()));
                assert!(workspace.can_use_transcript());
                assert!(workspace.saving_review(&first.id));
                workspace.receive_review_save(a, result);
            }
            assert!(!workspace.saving_review(&first.id));
            assert_eq!(
                workspace.review_save_state(&first.id) == Some(ReviewSaveState::Failed),
                fail
            );
            assert!(workspace.review_save_state("other").is_none());
            assert!(workspace.can_use_transcript());
            assert_eq!(workspace.error.get(), "");
            assert_eq!(workspace.status.get(), "기기에 저장했습니다.");
            assert_eq!(workspace.draft.get(), "두 번째 녹음");
            assert_eq!(workspace.current(), Some(saved_b));
        }
    });
}

#[test]
fn failed_save_releases_the_recording_and_keeps_an_active_draft_for_retry() {
    scenario(|| {
        let workspace = opened(&recording("meeting", "test"), vec![correction()]);
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let (failed, _) = save_draft(&workspace, "직접 고친 회의");
        workspace.receive_review_save(failed, Err("저장 실패".into()));
        assert_eq!(workspace.error.get(), "저장 실패");
        assert!(workspace.can_save_draft());
        assert_eq!(workspace.draft.get(), "직접 고친 회의");
        let (retry, _) = save_draft(&workspace, "직접 고친 회의");
        assert_eq!(workspace.error.get(), "");
        workspace.exit();
        workspace.receive_review_save(retry, Err("보관함 오류".into()));
        assert!(workspace.error.get().contains("보관함 오류"));
        assert!(workspace.can_use_transcript());
        assert_eq!(workspace.segments.get(), [correction()]);
        assert_eq!(workspace.flow.with(ReviewFlow::mode), ReviewMode::Browse);
        workspace.start(ReviewMode::Correction, &workspace.segments.get());
        let (write, saved) = save_draft(&workspace, "다시 저장");
        workspace.receive_review_save(write, Ok(saved.clone()));
        assert_eq!(workspace.current(), Some(saved));
        assert!(workspace.review_save_state("meeting").is_none());
        assert!(!workspace.can_save_draft());
    });
}

#[test]
fn only_an_open_pass_advances_on_judgment_or_confirmation() {
    scenario(|| {
        for (mode, action) in [
            (
                ReviewMode::Binary,
                Action::Judge {
                    verdict: Verdict::Yes,
                },
            ),
            (
                ReviewMode::Binary,
                Action::Judge {
                    verdict: Verdict::No,
                },
            ),
            (ReviewMode::Correction, Action::ConfirmCorrection),
            (
                ReviewMode::Correction,
                Action::CorrectAndConfirm {
                    text: "회의실".into(),
                },
            ),
        ] {
            for leave in [false, true] {
                let first = if mode == ReviewMode::Binary {
                    line()
                } else {
                    correction()
                };
                let next = Segment {
                    id: "next".into(),
                    ..first.clone()
                };
                let workspace = opened(&recording("meeting", "test"), vec![first, next.clone()]);
                workspace.start(mode, &workspace.segments.get());
                assert!(workspace.begin_review_save(&action).is_none());
                finish_playback(&workspace);
                let (write, saved) = prepare_write(&workspace, action.clone());
                if leave {
                    workspace.exit();
                }
                workspace.receive_review_save(write, Ok(saved.clone()));
                assert_eq!(workspace.segments.get()[0], saved);
                assert_eq!(workspace.current(), (!leave).then_some(next));
                assert!(workspace.proof.get().is_none());
                assert!(!workspace.flow.with(ReviewFlow::listened));
                assert!(workspace.can_use_transcript());
            }
        }
    });
}

#[test]
fn dismissing_a_mark_keeps_a_line_with_an_outstanding_correction() {
    scenario(|| {
        for needs_correction in [false, true] {
            let marked = Segment {
                error_marked_text: Some("회의".into()),
                needs_correction,
                ..line()
            };
            let workspace = opened(&recording("meeting", "test"), vec![marked]);
            workspace.start(ReviewMode::Correction, &workspace.segments.get());
            let (write, saved) = prepare_write(&workspace, Action::DismissErrorMark);
            workspace.receive_review_save(write, Ok(saved.clone()));
            assert!(saved.error_marked_text.is_none());
            assert_eq!(workspace.current(), needs_correction.then_some(saved));
        }
    });
}

#[test]
fn clearing_a_rejection_restarts_binary_review_only_if_the_editor_is_still_open() {
    scenario(|| {
        for leave in [false, true] {
            let rejected = Segment {
                verdict: Some(Verdict::No),
                ..correction()
            };
            let workspace = opened(&recording("meeting", "test"), vec![rejected]);
            workspace.start(ReviewMode::Correction, &workspace.segments.get());
            let (write, saved) = prepare_write(&workspace, Action::Invalidate);
            if leave {
                workspace.exit();
            }
            workspace.receive_review_save(write, Ok(saved.clone()));
            assert!(workspace.can_use_transcript());
            assert_eq!(workspace.segments.get(), std::slice::from_ref(&saved));
            if leave {
                assert_eq!(workspace.flow.with(ReviewFlow::mode), ReviewMode::Browse);
                assert!(workspace.current().is_none());
            } else {
                assert_eq!(workspace.flow.with(ReviewFlow::mode), ReviewMode::Binary);
                assert_eq!(workspace.current(), Some(saved));
                assert!(!workspace.can_accept_original());
            }
        }
    });
}

#[test]
fn a_failed_export_can_be_retried_without_changing_the_saved_transcript() {
    scenario(|| {
        let workspace = opened(&recording("meeting", "test"), vec![line()]);
        workspace.export(false);
        let first = workspace.navigation.get();
        workspace.receive_export(first, Err("저장할 수 없습니다.".into()));
        assert!(workspace.can_use_transcript());
        assert_eq!(workspace.error.get(), "저장할 수 없습니다.");
        workspace.export(false);
        assert_eq!(workspace.error.get(), "");
        workspace.receive_export(first, Ok(TextExport::FileSaved(false)));
        assert!(workspace.busy.get());
        workspace.receive_export(workspace.navigation.get(), Ok(TextExport::FileSaved(true)));
        assert_eq!(workspace.status.get(), "텍스트 파일을 저장했습니다.");
        workspace.export(true);
        workspace.receive_export(workspace.navigation.get(), Ok(TextExport::Copied));
        assert_eq!(workspace.status.get(), "저장한 글을 복사했습니다.");
        assert_eq!(workspace.segments.get(), [line()]);
        assert!(workspace.can_use_transcript());
    });
}
