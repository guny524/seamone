use crate::{LibraryService, store_tests::Fixture};
use seamone_core::{
    error_marks::{ErrorMark, ErrorMarkBatch},
    review::{Action, Request, SampleRange, Verdict},
};

fn request(segment: &seamone_core::review::Segment, action: Action) -> Request {
    Request {
        event_id: uuid::Uuid::new_v4().to_string(),
        segment_id: segment.id.clone(),
        expected_revision: segment.revision,
        action,
    }
}

#[test]
fn changed_recording_source_does_not_reach_the_service_transcriber() {
    use crate::inference::with_engine;
    use seamone_asr::{TranscribeError, Transcriber};
    use seamone_core::{
        TranscriptSegment,
        speech::{Language, LanguageChoice},
    };
    use std::{
        fs::OpenOptions,
        io::{Seek, SeekFrom, Write},
    };

    struct Counter(usize);
    impl Transcriber for Counter {
        fn transcribe(
            &mut self,
            _: &[f32],
            _: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
            self.0 += 1;
            Ok(vec![TranscriptSegment::new(0, 50, "test")])
        }
    }

    let fixture = Fixture::new();
    let service = LibraryService::new(fixture.store());
    let info = service.store().unwrap().import(&fixture.source).unwrap();
    let path = service
        .store()
        .unwrap()
        .audio
        .existing_path(&info.id)
        .unwrap();
    let mut file = OpenOptions::new().write(true).open(path).unwrap();
    file.seek(SeekFrom::Start(44)).unwrap();
    file.write_all(&123_i16.to_le_bytes()).unwrap();
    let choice = LanguageChoice::Fixed(Language::parse("ko").unwrap());
    let mut engine = Counter(0);
    let error =
        with_engine(&service, &info.id, &choice, &mut engine, "test", "fixture").unwrap_err();
    assert!(error.contains("원본과 다릅니다"), "{error}");
    assert_eq!(engine.0, 0);
    assert_eq!(
        service.transcription_progress(&info.id, None),
        Vec::<String>::new()
    );
    assert_eq!(service.store().unwrap().segments(&info.id).unwrap(), []);
    assert_eq!(service.store().unwrap().recording(&info.id).unwrap(), info);

    file.seek(SeekFrom::Start(44)).unwrap();
    file.write_all(&0_i16.to_le_bytes()).unwrap();
    drop(file);
    assert_eq!(
        with_engine(&service, &info.id, &choice, &mut engine, "test", "retry")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(engine.0, 1);
}

#[test]
fn transcription_progress_only_publishes_finished_lines_during_the_current_run() {
    use crate::inference::with_engine;
    use seamone_asr::{
        FakeTranscriber, RecordingReader, SegmentSink, TranscribeError, Transcriber,
    };
    use seamone_core::{
        TranscriptSegment,
        speech::{Language, LanguageChoice},
    };

    struct Partial<'a> {
        service: &'a LibraryService,
        id: &'a str,
        choice: &'a LanguageChoice,
    }

    impl Transcriber for Partial<'_> {
        fn transcribe(
            &mut self,
            _: &[f32],
            _: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
            unreachable!()
        }

        fn transcribe_recording(
            &mut self,
            _: usize,
            _: Option<&str>,
            _: &mut RecordingReader<'_>,
            emit: &mut SegmentSink<'_>,
        ) -> Result<(), TranscribeError> {
            let service = self.service;
            assert_eq!(
                service.transcription_progress(self.id, None),
                Vec::<String>::new()
            );
            emit(TranscriptSegment::new(0, 150, "첫 줄"))?;
            assert_eq!(service.transcription_progress(self.id, None), ["첫 줄"]);
            emit(TranscriptSegment::new(150, 350, "둘째 줄"))?;
            assert_eq!(
                service.transcription_progress(self.id, Some(0)),
                ["첫 줄", "둘째 줄"]
            );
            assert_eq!(
                service.transcription_progress(self.id, Some(1)),
                ["둘째 줄"]
            );
            assert_eq!(service.transcription_progress(self.id, None), ["둘째 줄"]);
            assert_eq!(
                service.transcription_progress("other", Some(0)),
                Vec::<String>::new()
            );
            assert_eq!(
                service.transcription_progress(self.id, Some(u32::MAX)),
                Vec::<String>::new()
            );
            assert_eq!(service.segments(self.id, 0).unwrap().segments, []);
            assert!(
                with_engine(
                    service,
                    self.id,
                    self.choice,
                    &mut FakeTranscriber::new(),
                    "test",
                    "duplicate"
                )
                .is_err()
            );
            emit(TranscriptSegment::new(50, 100, "순서가 잘못된 줄"))
        }
    }

    let fixture = Fixture::new();
    let service = LibraryService::new(fixture.store());
    let id = service.store().unwrap().import(&fixture.source).unwrap().id;
    let choice = LanguageChoice::Fixed(Language::parse("ko").unwrap());
    let mut engine = Partial {
        service: &service,
        id: &id,
        choice: &choice,
    };
    let error = with_engine(&service, &id, &choice, &mut engine, "test", "partial").unwrap_err();
    assert!(error.contains("잘못된 조각"), "{error}");
    assert_eq!(
        service.transcription_progress(&id, Some(0)),
        Vec::<String>::new()
    );
    assert_eq!(service.segments(&id, 0).unwrap().segments, []);
    let rows = with_engine(
        &service,
        &id,
        &choice,
        &mut FakeTranscriber::new(),
        "test",
        "retry",
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        service.transcription_progress(&id, None),
        Vec::<String>::new()
    );
    assert_eq!(service.segments(&id, 0).unwrap().segments, rows);
}

#[test]
fn language_setting_starts_unchosen_and_round_trips_through_the_service() {
    use seamone_core::speech::{Language, LanguageChoice};

    let fixture = Fixture::new();
    let service = LibraryService::new(fixture.store());
    assert_eq!(service.language().unwrap(), None);
    let arabic = LanguageChoice::Fixed(Language::parse("ar").unwrap());
    service.set_language(&arabic).unwrap();
    assert_eq!(service.language().unwrap(), Some(arabic));
    service.set_language(&LanguageChoice::Auto).unwrap();
    assert_eq!(service.language().unwrap(), Some(LanguageChoice::Auto));
}

#[test]
fn first_run_resumes_at_the_saved_step_once_a_language_is_chosen() {
    use seamone_core::{setup::Step, speech::LanguageChoice};

    let fixture = Fixture::new();
    let service = LibraryService::new(fixture.store());
    assert_eq!(service.setup_step().unwrap(), Step::Language);
    service.set_setup_step(Step::Model).unwrap();
    drop(service);
    let service = LibraryService::new(fixture.store());
    assert_eq!(service.setup_step().unwrap(), Step::Language);
    service.set_language(&LanguageChoice::Auto).unwrap();
    drop(service);
    let service = LibraryService::new(fixture.store());
    assert_eq!(service.setup_step().unwrap(), Step::Model);
    drop(service);
    for next in [Step::Permissions, Step::Practice, Step::Done] {
        LibraryService::new(fixture.store())
            .set_setup_step(next)
            .unwrap();
        let reopened = LibraryService::new(fixture.store());
        assert_eq!(reopened.setup_step().unwrap(), next);
        assert_eq!(reopened.language().unwrap(), Some(LanguageChoice::Auto));
    }

    let earlier = Fixture::new();
    let service = LibraryService::new(earlier.store());
    service.set_language(&LanguageChoice::Auto).unwrap();
    assert_eq!(service.setup_step().unwrap(), Step::Done);
}

#[test]
fn permissions_report_the_inserter_access_without_asking() {
    use seamone_core::permission::Access;

    let fixture = Fixture::new();
    let service = LibraryService {
        inserter: crate::insert::Inserter::Fake,
        ..LibraryService::new(fixture.store())
    };
    let permissions = service.permissions();
    assert_eq!(permissions.accessibility, Access::Granted);
    assert_eq!(
        permissions.microphone == Access::Unsupported,
        !cfg!(target_os = "macos")
    );
}

#[test]
fn dictated_text_goes_through_the_inserter_and_empty_text_is_not_sent() {
    use seamone_core::insert::Delivery;

    let fixture = Fixture::new();
    let service = LibraryService {
        inserter: crate::insert::Inserter::Fake,
        ..LibraryService::new(fixture.store())
    };
    assert_eq!(
        service.insert_text("회의 자료를 보냅니다."),
        Delivery::Inserted
    );
    assert_eq!(service.insert_text(""), Delivery::Empty);
}

#[test]
fn review_requires_completed_current_playback_and_replays_once() {
    let fixture = Fixture::new();
    let (store, segment) = fixture.transcribed();
    let service = LibraryService::new(store);
    let request = request(
        &segment,
        Action::Judge {
            verdict: Verdict::No,
        },
    );
    assert!(service.review(&request, None).is_err());
    let playback = service.playback(&segment.id, segment.revision).unwrap();
    assert!(service.review(&request, Some(&playback.session)).is_err());
    service
        .control_playback(&playback.session, seamone_core::playback::Action::Play)
        .unwrap();
    assert!(service.review(&request, Some(&playback.session)).is_err());
    service.listening.finish(&playback.session).unwrap();
    let rejected = service.review(&request, Some(&playback.session)).unwrap();
    assert!(rejected.verified.is_none());
    assert_eq!(service.review(&request, None).unwrap(), rejected);
}

#[test]
fn accelerated_previews_never_authorize_a_review_at_any_speed() {
    use seamone_core::playback::{PreviewSpeed, State};
    let fixture = Fixture::new();
    let (store, segment) = fixture.transcribed();
    let service = LibraryService::new(store);
    let review = request(
        &segment,
        Action::Judge {
            verdict: Verdict::Yes,
        },
    );
    for speed in [PreviewSpeed::OnePointTwo, PreviewSpeed::OnePointFive] {
        let preview = service
            .preview_at_speed(
                &segment.recording_id,
                segment.recording_revision,
                segment.range,
                speed,
            )
            .unwrap();
        let session = preview.session.unwrap();
        service.listening.finish(&session).unwrap();
        let completed = service.playback_status().unwrap();
        assert_eq!(completed.state, State::Finished);
        assert_eq!(completed.position, segment.range.end);
        assert!(service.review(&review, Some(&session)).is_err());
    }
    let original = service.playback(&segment.id, segment.revision).unwrap();
    service.listening.finish(&original.session).unwrap();
    assert!(
        service
            .review(&review, Some(&original.session))
            .unwrap()
            .verified
            .is_some()
    );
}

#[test]
fn preview_and_error_mark_require_new_full_playback_for_correction() {
    let fixture = Fixture::new();
    let (store, segment) = fixture.transcribed();
    let service = LibraryService::new(store);
    let mark = ErrorMark {
        id: "mark".into(),
        recording_id: segment.recording_id.clone(),
        recording_revision: segment.recording_revision,
        range: SampleRange {
            start: segment.range.start,
            end: segment.range.start + 16,
        },
        speaker: None,
    };
    let preview = service
        .recording_playback(&mark.recording_id, mark.recording_revision, mark.range)
        .unwrap();
    assert_ne!(preview, "");
    let preview_session = service
        .play_recording(
            &segment.recording_id,
            segment.recording_revision,
            mark.range,
        )
        .unwrap();
    service
        .listening
        .finish(preview_session.session.as_deref().unwrap())
        .unwrap();
    assert!(service.playback_status().unwrap().heard);
    let old = service.playback(&segment.id, segment.revision).unwrap();
    service.listening.finish(&old.session).unwrap();
    service.save_error_mark(&mark).unwrap();
    service.save_error_mark(&mark).unwrap();
    assert_eq!(
        service.error_marks(&segment.recording_id, 0).unwrap().marks,
        vec![mark]
    );
    let mut request = request(
        &segment,
        Action::CorrectAndConfirm {
            text: "고친 말".into(),
        },
    );
    request.expected_revision += 1;
    assert!(service.review(&request, Some(&old.session)).is_err());
    let full = service
        .playback(&segment.id, request.expected_revision)
        .unwrap();
    assert!(service.review(&request, Some(&full.session)).is_err());
    service.listening.finish(&full.session).unwrap();
    let unchanged = Request {
        action: Action::ConfirmCorrection,
        event_id: "unchanged".into(),
        ..request.clone()
    };
    assert!(service.review(&unchanged, Some(&full.session)).is_err());
    let corrected = service.review(&request, Some(&full.session)).unwrap();
    assert_eq!(corrected.range, segment.range);
    assert_eq!(corrected.verified.unwrap().text(), "고친 말");
}

#[test]
fn correction_rejects_stale_revisions_and_preserves_verified_export() {
    let fixture = Fixture::new();
    let (store, segment) = fixture.transcribed();
    let service = LibraryService::new(store);
    let playback = service.playback(&segment.id, segment.revision).unwrap();
    service.listening.finish(&playback.session).unwrap();
    let draft = request(
        &segment,
        Action::SaveDraft {
            text: "수정 초안".into(),
        },
    );
    let saved = service.review(&draft, None).unwrap();
    let stale = Request {
        event_id: "stale".into(),
        ..draft
    };
    assert!(
        service
            .review(&stale, None)
            .unwrap_err()
            .contains("다른 수정본")
    );
    let confirm = request(&saved, Action::ConfirmCorrection);
    assert!(service.review(&confirm, Some(&playback.session)).is_err());
    let playback = service.playback(&saved.id, saved.revision).unwrap();
    service.listening.finish(&playback.session).unwrap();
    let confirmed = service.review(&confirm, Some(&playback.session)).unwrap();
    assert!(
        service
            .store()
            .unwrap()
            .eligible(&confirmed.id, confirmed.revision)
            .is_ok()
    );
    assert_eq!(
        service.export_text(&segment.recording_id).unwrap(),
        "수정 초안"
    );
    drop(service);
    let reopened = LibraryService::open(&fixture.root.join("app")).unwrap();
    assert_eq!(
        reopened
            .segments(&segment.recording_id, 0)
            .unwrap()
            .segments[0],
        confirmed
    );
}

#[test]
fn overlapping_correction_requires_its_own_playback_and_keeps_both_lines_on_reopen() {
    use seamone_core::{
        TranscriptSegment,
        playback::Action::Play,
        review_flow::{Frame, ReviewFlow, ReviewMode},
    };

    let fixture = Fixture::new();
    let mut store = fixture.store();
    let info = store.import(&fixture.source).unwrap();
    let lines = ["금요일입니다.", "묘요일이요."].map(|text| TranscriptSegment::new(200, 800, text));
    store
        .commit_transcription(
            &info,
            lines.into(),
            "test",
            "overlap",
            seamone_core::speech::Language::parse("ko").ok(),
        )
        .unwrap();
    let service = LibraryService::new(store);
    service
        .save_error_mark(&ErrorMark {
            id: "overlap".into(),
            recording_id: info.id.clone(),
            recording_revision: info.revision,
            range: SampleRange {
                start: 6_400,
                end: 9_600,
            },
            speaker: None,
        })
        .unwrap();
    let lines = service.segments(&info.id, 0).unwrap().segments;
    let [first, second] = lines.as_slice() else {
        panic!("두 전사가 모두 남아야 한다");
    };
    assert_eq!(first.range, second.range);
    let mut flow = ReviewFlow::default();
    flow.start(ReviewMode::Correction, &lines);
    let old = service.playback(&first.id, first.revision).unwrap();
    service.listening.finish(&old.session).unwrap();
    assert!(flow.select_correction(&Frame::from(second)));
    let correction = request(
        second,
        Action::CorrectAndConfirm {
            text: "목요일이요.".into(),
        },
    );
    assert!(service.review(&correction, Some(&old.session)).is_err());

    let ticket = flow.play().unwrap();
    let selected = service
        .playback(&ticket.frame.id, ticket.frame.revision)
        .unwrap();
    assert!(flow.loaded(&ticket));
    let start = service.control_playback(&selected.session, Play).unwrap();
    assert_eq!(start.position, 3_200);
    service.listening.advance(14_400).unwrap();
    let middle = service.playback_status().unwrap();
    assert!((3_201..12_800).contains(&middle.position));
    assert!(!middle.heard);
    assert!(
        service
            .review(&correction, Some(&selected.session))
            .is_err()
    );
    assert_eq!(service.library().unwrap().pending_training, 0);
    service.listening.advance(24_000).unwrap();
    let end = service.playback_status().unwrap();
    assert_eq!(end.position, 12_800);
    assert!(end.heard && flow.ended(&ticket));
    let save = flow.submit(true).unwrap();
    let confirmed = service
        .review(&correction, Some(&selected.session))
        .unwrap();
    assert!(flow.saved(&save, &confirmed, true));
    assert_eq!(flow.frame(), Some(&Frame::from(first)));
    assert!(!flow.listened());
    drop(service);

    let reopened = LibraryService::open(&fixture.root.join("app")).unwrap();
    let saved = reopened.segments(&info.id, 0).unwrap().segments;
    assert_eq!(saved, [first.clone(), confirmed]);
    assert!(saved[0].awaits_correction());
    assert_eq!(saved[1].machine_text, second.machine_text);
    assert_eq!(saved[1].verified.as_ref().unwrap().text(), "목요일이요.");
    assert_eq!(
        reopened.export_text(&info.id).unwrap(),
        "금요일입니다.\n목요일이요."
    );
    assert_eq!(reopened.library().unwrap().pending_training, 1);
}

#[test]
fn batch_saves_disjoint_ranges_idempotently() {
    let fixture = Fixture::new();
    let (store, segment) = fixture.transcribed();
    let service = LibraryService::new(store);
    let batch = ErrorMarkBatch {
        id: "batch".into(),
        recording_id: segment.recording_id.clone(),
        recording_revision: segment.recording_revision,
        ranges: vec![
            SampleRange {
                start: 0,
                end: 4_000,
            },
            SampleRange {
                start: 8_000,
                end: 10_000,
            },
        ],
        speaker: None,
        others: Vec::new(),
    };
    service.save_error_marks(&batch).unwrap();
    service.save_error_marks(&batch).unwrap();
    assert_eq!(
        service
            .error_marks(&segment.recording_id, 0)
            .unwrap()
            .marks
            .iter()
            .map(|mark| mark.range)
            .collect::<Vec<_>>(),
        batch.ranges
    );
}

#[test]
fn closing_the_window_stops_copying_a_document_without_publishing_it() {
    use std::{cell::Cell, io::Read};
    let fixture = Fixture::new();
    let root = fixture.root.join("app");
    let service = LibraryService::open(&root).unwrap();
    let mut source = std::io::repeat(0).take(3 * 1024 * 1024);
    let active = Cell::new(true);
    let result = service.import_stream("stream.wav".into(), &mut source, || active.replace(false));
    assert!(result.unwrap_err().contains("창이 닫혀"));
    assert!(source.limit() > 0 && source.limit() < 3 * 1024 * 1024);
    assert_eq!(service.library().unwrap().recordings, []);
    assert_eq!(std::fs::read_dir(root.join("audio")).unwrap().count(), 0);
}

#[test]
fn closing_the_window_after_hashing_prevents_the_database_insert() {
    let fixture = Fixture::new();
    let app = fixture.root.join("app");
    let service = LibraryService::open(&app).unwrap();
    let result = service.import_path(&fixture.source, || service.store.try_lock().is_ok());
    assert!(result.unwrap_err().contains("창이 닫혀"));
    assert_eq!(service.library().unwrap().recordings, []);
    assert_eq!(std::fs::read_dir(app.join("audio")).unwrap().count(), 0);
    service.import_path(&fixture.source, || true).unwrap();
    assert_eq!(service.library().unwrap().recordings.len(), 1);
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
#[test]
fn changing_a_selected_model_reports_a_recovery_action_without_the_local_path() {
    let fixture = Fixture::new();
    let service = LibraryService::open(&fixture.root.join("app")).unwrap();
    let info = service.import_path(&fixture.source, || true).unwrap();
    let path = fixture.source.to_str().unwrap();
    service
        .store()
        .unwrap()
        .set_setting("whisper_model", path)
        .unwrap();
    let error = service.transcribe(&info.id).unwrap_err();
    assert!(error.contains("SHA-256") && error.contains("필요하면 새로 내려받습니다"));
    assert!(!error.contains(path));
    assert_eq!(service.library().unwrap().recordings, [info]);
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
#[test]
fn a_file_with_another_digest_is_refused_with_the_shared_reason_and_left_to_the_caller() {
    let fixture = Fixture::new();
    let service = LibraryService::open(&fixture.root.join("app")).unwrap();
    assert_eq!(
        service.select_model(&fixture.source).unwrap_err(),
        seamone_core::model::DIGEST_MISMATCH
    );
    assert!(fixture.source.exists());
    assert_eq!(
        service.store().unwrap().setting("whisper_model").unwrap(),
        None
    );
}

#[test]
fn document_stream_import_reopens_and_rechecks_permission_before_commit() {
    struct Stream<'a>(&'a [u8]);
    impl std::io::Read for Stream<'_> {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(output)
        }
    }
    let fixture = Fixture::new();
    let service = LibraryService::open(&fixture.root.join("app")).unwrap();
    let bytes = std::fs::read(&fixture.source).unwrap();
    assert!(
        service
            .import_stream("denied.wav".into(), Stream(&bytes), || false)
            .is_err()
    );
    assert_eq!(service.library().unwrap().recordings, []);
    let recording = service
        .import_stream("stream.wav".into(), Stream(&bytes), || true)
        .unwrap();
    assert_eq!(recording.samples, 16_000);
    drop(service);
    let reopened = LibraryService::open(&fixture.root.join("app")).unwrap();
    assert_eq!(
        reopened.library().unwrap().recordings,
        vec![recording.clone()]
    );
    assert_ne!(
        reopened
            .recording_playback(
                &recording.id,
                recording.revision,
                SampleRange { start: 0, end: 16 }
            )
            .unwrap(),
        ""
    );
}

#[test]
fn opened_file_import_uses_the_runtime_display_name_and_permission_check() {
    let fixture = Fixture::new();
    let service = LibraryService::open(&fixture.root.join("app")).unwrap();
    let open = || std::fs::File::open(&fixture.source).unwrap();
    assert!(
        service
            .import_file("/private/denied.wav", open(), || false)
            .is_err()
    );
    assert_eq!(service.library().unwrap().recordings, []);
    let long_name = format!("{}.wav", "가".repeat(201));
    for (path, expected) in [
        (std::path::PathBuf::from("/"), "가져온 음성".to_string()),
        (
            std::path::PathBuf::from("/private").join(&long_name),
            long_name.chars().take(200).collect(),
        ),
    ] {
        let saved = service.import_file(path, open(), || true).unwrap();
        assert_eq!(saved.name, expected);
        assert_eq!(saved.samples, 16_000);
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[test]
fn capture_saves_cancels_and_defers_close_until_unsaved_audio_is_discarded() {
    use seamone_core::capture::Status;
    use std::time::{Duration, Instant};
    let fixture = Fixture::new();
    let mut service = LibraryService::open(&fixture.root.join("app")).unwrap();
    service.recorder = crate::capture::Recorder::fake();
    for save in [false, true] {
        let started = service.start_recording().unwrap();
        let (Status::Starting { session_id } | Status::Recording { session_id, .. }) = started
        else {
            panic!("{started:?}")
        };
        assert!(service.start_recording().is_err());
        let deadline = Instant::now() + Duration::from_secs(2);
        while !matches!(service.capture_status(), Status::Recording { .. }) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let saved = service.finish_recording(&session_id, save).unwrap();
        assert!(service.finish_recording(&session_id, save).is_err());
        if save {
            let info = saved.unwrap();
            assert_eq!(info.samples, 16_000);
            let (_, mut reader) = service
                .store()
                .unwrap()
                .prepare_transcription(&info.id)
                .unwrap();
            let audio = crate::audio::transcription::read(&mut reader, 1000..1001).unwrap();
            assert!((audio[0] - 0.25).abs() < f32::EPSILON);
        } else {
            assert!(saved.is_none());
        }
    }
    service.start_recording().unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !matches!(service.capture_status(), Status::Recording { .. }) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!service.request_close());
    let deadline = Instant::now() + Duration::from_secs(2);
    let session_id = loop {
        if let Status::Interrupted {
            session_id, reason, ..
        } = service.capture_status()
        {
            assert!(reason.contains("창을 닫기 전에"));
            break session_id;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    };
    service.finish_recording(&session_id, false).unwrap();
    assert!(service.request_close());
    service.close();
    assert_eq!(service.library().unwrap().recordings.len(), 1);
}
