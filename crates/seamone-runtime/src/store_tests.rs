use crate::{audio::canonical_spec, playback_evidence::mutate_after_playback, store::Store};
use seamone_asr::FakeTranscriber;
use seamone_core::error_marks::{ErrorMark, ErrorMarkBatch, SpeakerLine, SpeakerRanges};
use seamone_core::review::{Action, LabelSource, Request, SampleRange, Segment, Verdict};
use seamone_core::speech::{Language, LanguageChoice};
use std::{fs, io::Cursor, path::PathBuf};
use uuid::Uuid;

pub(crate) fn system_entropy(bytes: &mut [u8]) -> std::io::Result<()> {
    getrandom::fill(bytes).map_err(std::io::Error::other)
}

pub(crate) struct Fixture {
    pub(crate) root: PathBuf,
    pub(crate) source: PathBuf,
}
impl Fixture {
    pub(crate) fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.tmp/native-tests")
            .join(Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let source = root.join("input.wav");
        let mut wav = hound::WavWriter::create(&source, canonical_spec()).unwrap();
        for n in 0_i16..16_000 {
            wav.write_sample(n).unwrap();
        }
        wav.finalize().unwrap();
        Self { root, source }
    }
    pub(crate) fn store(&self) -> Store {
        Store::open(&self.root.join("app")).unwrap()
    }
    pub(crate) fn transcribed(&self) -> (Store, Segment) {
        let mut store = self.store();
        let info = store.import(&self.source).unwrap();
        let mut engine = FakeTranscriber::new().with_texts(vec!["네 안녕하세요".into()]);
        let segments = store
            .transcribe(
                &info.id,
                &mut engine,
                &LanguageChoice::Auto,
                "test",
                "fixture-v1",
            )
            .unwrap();
        (store, segments[0].clone())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn request(segment: &Segment, action: Action) -> Request {
    Request {
        event_id: Uuid::new_v4().to_string(),
        segment_id: segment.id.clone(),
        expected_revision: segment.revision,
        action,
    }
}

#[test]
fn saved_error_marks_reopen_and_flag_only_overlapping_rows_without_relabeling() {
    use seamone_core::TranscriptSegment;

    let f = Fixture::new();
    let mut store = f.store();
    let info = store.import(&f.source).unwrap();
    let lines = [(0, 300, "가"), (300, 600, "나"), (700, 1000, "다")];
    let original = store
        .commit_transcription(
            &info,
            lines
                .into_iter()
                .map(|(start_ms, end_ms, text)| TranscriptSegment {
                    start_ms,
                    end_ms,
                    text: text.into(),
                    speaker: None,
                    timing: None,
                })
                .collect(),
            "test",
            "fixture-v1",
            Language::parse("ko").ok(),
        )
        .unwrap();
    let checked = mutate_after_playback(
        &mut store,
        &request(
            &original[0],
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let draft = mutate_after_playback(
        &mut store,
        &request(
            &original[1],
            Action::SaveDraft {
                text: "수정 초안".into(),
            },
        ),
    )
    .unwrap();

    let mark = ErrorMark {
        id: Uuid::new_v4().to_string(),
        recording_id: info.id.clone(),
        recording_revision: info.revision,
        range: SampleRange {
            start: 4500,
            end: 6500,
        },
        speaker: None,
    };
    let mut second_connection = f.store();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            barrier.wait();
            store.save_error_mark(&mark).unwrap();
        });
        barrier.wait();
        second_connection.save_error_mark(&mark).unwrap();
        first.join().unwrap();
    });

    let mut gap = mark.clone();
    gap.id = Uuid::new_v4().to_string();
    gap.range = SampleRange {
        start: 9600,
        end: 11_200,
    };
    assert!(
        second_connection
            .save_error_mark(&ErrorMark {
                id: mark.id.clone(),
                ..gap.clone()
            })
            .is_err()
    );
    second_connection.save_error_mark(&gap).unwrap();

    let store = f.store();
    assert_eq!(
        store.error_mark_page(&info.id, 0).unwrap().marks,
        vec![mark, gap]
    );
    let affected = store.segments(&info.id).unwrap();
    for (row, old) in affected.iter().take(2).zip([checked, draft]) {
        assert_eq!(row.range, old.range);
        assert_eq!(row.machine_text, old.machine_text);
        assert_eq!(row.text, old.text);
        assert_eq!(row.verdict, old.verdict);
        assert_eq!(row.revision, old.revision + 1);
        assert!(row.needs_review());
        assert_eq!(row.needs_correction, old.needs_correction);
        assert_eq!(row.error_marked_text.as_deref(), Some(old.text.as_str()));
        assert!(row.verified.is_none());
        assert!(store.eligible(&row.id, row.revision).is_err());
    }
    assert_eq!(affected[2], original[2]);
    assert_eq!(store.library(false).unwrap().pending_training, 0);
}

#[test]
fn batch_rolls_back_all_ranges_and_same_id_retries_once() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let checked = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let zero_and_one = SampleRange {
        start: 0,
        end: 4_000,
    };
    let four = SampleRange {
        start: 8_000,
        end: 10_000,
    };
    let batch = ErrorMarkBatch {
        id: "two branches".into(),
        recording_id: checked.recording_id.clone(),
        recording_revision: checked.recording_revision,
        ranges: vec![four, zero_and_one, four],
        speaker: None,
        others: Vec::new(),
    };
    let db = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_second BEFORE INSERT ON error_marks WHEN NEW.start_sample=8000 BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    assert!(store.save_error_marks(&batch).is_err());
    assert_eq!(store.segment(&checked.id).unwrap(), checked);
    assert_eq!(store.library(false).unwrap().pending_training, 1);
    assert_eq!(
        store.error_mark_page(&batch.recording_id, 0).unwrap().marks,
        []
    );
    db.execute_batch("DROP TRIGGER fail_second;").unwrap();

    let invalid = ErrorMarkBatch {
        ranges: vec![
            zero_and_one,
            SampleRange {
                start: 15_999,
                end: 16_001,
            },
        ],
        ..batch.clone()
    };
    assert!(store.save_error_marks(&invalid).is_err());
    assert!(
        store
            .save_error_marks(&ErrorMarkBatch {
                recording_revision: batch.recording_revision + 1,
                ..batch.clone()
            })
            .is_err()
    );
    assert_eq!(store.segment(&checked.id).unwrap(), checked);

    store.save_error_marks(&batch).unwrap();
    drop(store);
    let mut store = f.store();
    store
        .save_error_marks(&ErrorMarkBatch {
            ranges: vec![zero_and_one, four],
            ..batch.clone()
        })
        .unwrap();
    assert!(
        store
            .save_error_marks(&ErrorMarkBatch {
                ranges: vec![zero_and_one],
                ..batch.clone()
            })
            .is_err()
    );
    let saved = store.error_mark_page(&batch.recording_id, 0).unwrap().marks;
    assert_eq!(
        saved.iter().map(|mark| mark.range).collect::<Vec<_>>(),
        [zero_and_one, four]
    );
    let marked = store.segment(&checked.id).unwrap();
    assert_eq!(marked.revision, checked.revision + 1);
    assert_eq!(
        marked.error_marked_text.as_deref(),
        Some(checked.text.as_str())
    );
    assert_eq!(store.library(false).unwrap().pending_training, 0);
    assert!(store.eligible(&marked.id, marked.revision).is_err());
}

#[test]
fn remarking_dismissed_audio_refreshes_review_without_duplicate_sample_rows() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let zero_and_one = SampleRange {
        start: 0,
        end: 4_000,
    };
    let four = SampleRange {
        start: 8_000,
        end: 10_000,
    };
    let batch = ErrorMarkBatch {
        id: "first review".into(),
        recording_id: segment.recording_id.clone(),
        recording_revision: segment.recording_revision,
        ranges: vec![zero_and_one, four],
        speaker: None,
        others: Vec::new(),
    };
    store.save_error_marks(&batch).unwrap();
    let marked = store.segment(&segment.id).unwrap();
    let dismissed =
        mutate_after_playback(&mut store, &request(&marked, Action::DismissErrorMark)).unwrap();
    store.save_error_marks(&batch).unwrap();
    assert_eq!(store.segment(&segment.id).unwrap(), dismissed);

    store
        .save_error_marks(&ErrorMarkBatch {
            id: "later review".into(),
            ..batch.clone()
        })
        .unwrap();
    let marked_again = store.segment(&segment.id).unwrap();
    assert_eq!(marked_again.revision, dismissed.revision + 1);
    assert_eq!(
        marked_again.error_marked_text.as_deref(),
        Some(dismissed.text.as_str())
    );
    assert_eq!(
        store
            .error_mark_page(&batch.recording_id, 0)
            .unwrap()
            .marks
            .iter()
            .map(|mark| mark.range)
            .collect::<Vec<_>>(),
        [zero_and_one, four]
    );
    store
        .save_error_marks(&ErrorMarkBatch {
            id: "partly new audio".into(),
            ranges: vec![
                SampleRange {
                    start: 3_000,
                    end: 9_000,
                },
                SampleRange {
                    start: 3_500,
                    end: 5_000,
                },
            ],
            ..batch.clone()
        })
        .unwrap();
    let marks = store.error_mark_page(&batch.recording_id, 0).unwrap().marks;
    assert_eq!(
        marks.iter().map(|mark| mark.range).collect::<Vec<_>>(),
        [
            zero_and_one,
            four,
            SampleRange {
                start: 4_000,
                end: 8_000
            }
        ]
    );
}

fn speaker_lines(f: &Fixture) -> (Store, Vec<Segment>) {
    let mut store = f.store();
    let info = store.import(&f.source).unwrap();
    let segments = store
        .commit_transcription(
            &info,
            [
                (100, 800, Some(" A ")),
                (200, 900, Some("B")),
                (200, 700, Some("  ")),
            ]
            .into_iter()
            .map(
                |(start_ms, end_ms, speaker)| seamone_core::TranscriptSegment {
                    start_ms,
                    end_ms,
                    text: "같은 때 한 말".into(),
                    speaker: speaker.map(str::to_owned),
                    timing: None,
                },
            )
            .collect(),
            "test",
            "speakers",
            Language::parse("ko").ok(),
        )
        .unwrap();
    (store, segments)
}

#[test]
fn speakers_survive_reopening_while_blank_names_stay_unknown_and_long_names_are_rejected() {
    let f = Fixture::new();
    let (mut store, saved) = speaker_lines(&f);
    let info = store.import(&f.source).unwrap();
    let mut unnamed = seamone_core::TranscriptSegment {
        start_ms: 0,
        end_ms: 100,
        text: "글".into(),
        speaker: Some("가".repeat(43)),
        timing: None,
    };
    for rejected in [true, false] {
        let result = store.commit_transcription(
            &info,
            vec![unnamed.clone()],
            "test",
            "long-name",
            Language::parse("ko").ok(),
        );
        assert_eq!(result.is_err(), rejected);
        unnamed.speaker = None;
    }
    drop(store);
    let reopened = f.store().segments(&saved[0].recording_id).unwrap();
    assert_eq!(reopened, saved);
    assert_eq!(
        reopened
            .iter()
            .map(|segment| segment.speaker.as_deref())
            .collect::<Vec<_>>(),
        [Some("A"), Some("B"), None]
    );
}

#[test]
fn marking_one_speaker_keeps_the_overlapping_speakers_confirmed_until_they_are_marked() {
    let f = Fixture::new();
    let (mut store, saved) = speaker_lines(&f);
    let checked = confirm_all(&mut store, &saved);
    let id = &saved[0].recording_id;
    let range = SampleRange {
        start: 4_800,
        end: 8_000,
    };
    let batch = |name: &str, speaker: Option<SpeakerLine>| ErrorMarkBatch {
        id: name.into(),
        recording_id: id.clone(),
        recording_revision: 1,
        ranges: vec![range],
        speaker,
        others: Vec::new(),
    };
    let confirmed = |store: &Store| {
        store
            .segments(id)
            .unwrap()
            .iter()
            .map(|segment| segment.verified.is_some())
            .collect::<Vec<_>>()
    };
    let named = |name: &str| Some(SpeakerLine::Named(name.into()));

    assert!(
        store
            .save_error_marks(&batch("absent", named("C")))
            .is_err()
    );
    assert_eq!(confirmed(&store), [true, true, true]);
    assert_eq!(store.library(false).unwrap().pending_training, 3);

    store.save_error_marks(&batch("a", named("A"))).unwrap();
    store.save_error_marks(&batch("a", named("A"))).unwrap();
    assert!(store.save_error_marks(&batch("a", named("B"))).is_err());
    assert_eq!(confirmed(&store), [false, true, true]);
    assert_eq!(store.segments(id).unwrap()[1..], checked[1..]);
    assert_eq!(store.library(false).unwrap().pending_training, 2);

    store
        .save_error_marks(&batch("unknown", Some(SpeakerLine::Unknown)))
        .unwrap();
    assert_eq!(confirmed(&store), [false, true, false]);
    store.save_error_marks(&batch("all", None)).unwrap();
    assert_eq!(confirmed(&store), [false, false, false]);
    store.save_error_marks(&batch("again", named("B"))).unwrap();
    assert_eq!(store.library(false).unwrap().pending_training, 0);
    drop(store);

    let marks = f.store().error_mark_page(id, 0).unwrap().marks;
    assert!(marks.iter().all(|mark| mark.range == range));
    assert_eq!(
        marks
            .into_iter()
            .map(|mark| mark.speaker)
            .collect::<Vec<_>>(),
        [named("A"), Some(SpeakerLine::Unknown), None, named("B")]
    );
}

fn confirm_all(store: &mut Store, segments: &[Segment]) -> Vec<Segment> {
    segments
        .iter()
        .map(|segment| {
            mutate_after_playback(
                store,
                &request(
                    segment,
                    Action::Judge {
                        verdict: Verdict::Yes,
                    },
                ),
            )
            .unwrap()
        })
        .collect()
}

fn marks_for_a_and_b(recording_id: &str) -> ErrorMarkBatch {
    ErrorMarkBatch {
        id: "a and b".into(),
        recording_id: recording_id.into(),
        recording_revision: 1,
        ranges: vec![SampleRange {
            start: 4_800,
            end: 8_000,
        }],
        speaker: Some(SpeakerLine::Named("A".into())),
        others: vec![SpeakerRanges {
            ranges: vec![SampleRange {
                start: 9_600,
                end: 11_200,
            }],
            speaker: Some(SpeakerLine::Named("B".into())),
        }],
    }
}

fn assert_nothing_marked(store: &Store, confirmed: &[Segment]) {
    let id = &confirmed[0].recording_id;
    assert_eq!(store.segments(id).unwrap(), confirmed);
    assert_eq!(
        u64::try_from(confirmed.len()),
        Ok(store.library(false).unwrap().pending_training)
    );
    assert_eq!(store.error_mark_page(id, 0).unwrap().marks, []);
}

#[test]
fn marks_for_several_speakers_are_saved_together_or_not_at_all() {
    let f = Fixture::new();
    let (mut store, saved) = speaker_lines(&f);
    let checked = confirm_all(&mut store, &saved);
    let id = &saved[0].recording_id;
    let batch = marks_for_a_and_b(id);

    let db = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_second_speaker BEFORE INSERT ON error_marks WHEN NEW.start_sample=9600 BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    assert_eq!(store.save_error_marks(&batch).unwrap_err(), "test failure");
    assert_nothing_marked(&store, &checked);
    db.execute_batch("DROP TRIGGER fail_second_speaker;")
        .unwrap();

    store.save_error_marks(&batch).unwrap();
    store.save_error_marks(&batch).unwrap();
    let conflicting = ErrorMarkBatch {
        others: Vec::new(),
        ..batch.clone()
    };
    assert!(store.save_error_marks(&conflicting).is_err());
    let after = store.segments(id).unwrap();
    for (before, now) in checked.iter().zip(&after).take(2) {
        assert_eq!(now.verified, None);
        assert_eq!(now.revision, before.revision + 1);
        assert_eq!(now.error_marked_text.as_ref(), Some(&before.text));
    }
    assert_eq!(after[2], checked[2]);
    assert_eq!(store.library(false).unwrap().pending_training, 1);

    let [first, second] = [batch.ranges[0], batch.others[0].ranges[0]];
    let named = |name: &str| Some(SpeakerLine::Named(name.into()));
    let everyone = ErrorMarkBatch {
        id: "everyone and a".into(),
        speaker: None,
        others: vec![SpeakerRanges {
            ranges: vec![first],
            speaker: named("A"),
        }],
        ..batch
    };
    store.save_error_marks(&everyone).unwrap();
    for (before, now) in after.iter().zip(store.segments(id).unwrap()) {
        assert_eq!(now.revision, before.revision + 1);
    }
    drop(store);
    assert_eq!(
        f.store()
            .error_mark_page(id, 0)
            .unwrap()
            .marks
            .into_iter()
            .map(|mark| (mark.speaker, mark.range))
            .collect::<Vec<_>>(),
        [(named("A"), first), (named("B"), second), (None, first)]
    );
}

#[test]
fn one_invalid_speaker_rejects_the_marks_of_every_speaker() {
    let f = Fixture::new();
    let (mut store, saved) = speaker_lines(&f);
    let checked = confirm_all(&mut store, &saved);
    let batch = marks_for_a_and_b(&saved[0].recording_id);
    let valid = &batch.others[0];
    let absent = SpeakerRanges {
        speaker: Some(SpeakerLine::Named("C".into())),
        ..valid.clone()
    };
    let outside = SpeakerRanges {
        ranges: vec![SampleRange {
            start: 15_999,
            end: 16_001,
        }],
        ..valid.clone()
    };
    let empty = SpeakerRanges {
        ranges: Vec::new(),
        ..valid.clone()
    };
    for others in [
        vec![absent],
        vec![outside],
        vec![empty],
        vec![valid.clone(); 256],
    ] {
        let request = ErrorMarkBatch {
            others,
            ..batch.clone()
        };
        assert!(store.save_error_marks(&request).is_err());
        assert_nothing_marked(&store, &checked);
    }
}

#[test]
fn a_speaker_mark_is_kept_on_top_of_a_mark_for_every_speaker() {
    let f = Fixture::new();
    let (mut store, saved) = speaker_lines(&f);
    let id = &saved[0].recording_id;
    let named = |name: &str| Some(SpeakerLine::Named(name.into()));
    let range = |start, end| SampleRange { start, end };
    let mut save = |name: &str, speaker, range| {
        store
            .save_error_marks(&ErrorMarkBatch {
                id: name.into(),
                recording_id: id.clone(),
                recording_revision: 1,
                ranges: vec![range],
                speaker,
                others: Vec::new(),
            })
            .unwrap();
    };
    save("everyone", None, range(0, 16_000));
    save("b", named("B"), range(4_000, 8_000));
    save("b again", named("B"), range(5_000, 9_000));
    save("unknown", Some(SpeakerLine::Unknown), range(4_000, 8_000));
    save("everyone again", None, range(4_000, 8_000));
    drop(store);
    assert_eq!(
        f.store()
            .error_mark_page(id, 0)
            .unwrap()
            .marks
            .into_iter()
            .map(|mark| (mark.speaker, mark.range))
            .collect::<Vec<_>>(),
        [
            (None, range(0, 16_000)),
            (named("B"), range(4_000, 8_000)),
            (named("B"), range(8_000, 9_000)),
            (Some(SpeakerLine::Unknown), range(4_000, 8_000)),
        ]
    );
}

#[test]
fn version_four_library_marks_only_transcribed_recordings_korean_and_keeps_korean_setting() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let pending = store.import(&f.source).unwrap();
    drop(store);
    let old = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    old.execute_batch(
        "DROP TABLE cleanup_sources; DROP TABLE cleanup_labels; DROP TABLE recording_context;
         UPDATE recordings SET info=json_remove(info,'$.language'); DELETE FROM settings WHERE key='language'; ALTER TABLE error_marks DROP COLUMN speaker; PRAGMA user_version = 4;",
    )
    .unwrap();
    drop(old);

    let store = f.store();
    let korean = Language::parse("ko").unwrap();
    assert_eq!(
        store.recording(&segment.recording_id).unwrap().language,
        Some(korean.clone())
    );
    assert_eq!(store.recording(&pending.id).unwrap().language, None);
    assert_eq!(
        store.chosen_language().unwrap(),
        Some(LanguageChoice::Fixed(korean))
    );
    assert_eq!(f.store().chosen_language(), store.chosen_language());
}

#[test]
fn version_five_keeps_originals_and_pending_jobs_without_guessing_recording_details() {
    use seamone_core::review::{LabelState, RecordingKind};

    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    store
        .set_setting(
            LanguageChoice::SETTING_KEY,
            LanguageChoice::Auto.setting_value(),
        )
        .unwrap();
    let verified = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let saved = store.recording(&segment.recording_id).unwrap();
    drop(store);
    let old = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    old.execute_batch(
        "DROP TABLE cleanup_sources; DROP TABLE cleanup_labels; DROP TABLE recording_context;
         ALTER TABLE error_marks DROP COLUMN speaker; PRAGMA user_version = 5;",
    )
    .unwrap();
    drop(old);

    let mut store = f.store();
    let library = store.library(false).unwrap();
    let summary = &library.summaries[&saved.id];
    assert_eq!(summary.kind, RecordingKind::Existing);
    assert_eq!(summary.original, LabelState::Confirmed);
    assert!(summary.saved_at.is_none() && summary.target_app.is_none());
    assert!(summary.preview.is_none() && summary.cleanup.is_none());
    assert!(store.cleanup_label(&saved.id).is_err());
    assert_eq!(store.chosen_language().unwrap(), Some(LanguageChoice::Auto));
    assert_eq!(store.recording(&saved.id).unwrap(), saved);
    assert_eq!(store.segment(&verified.id).unwrap(), verified);
    assert_eq!(library.pending_training, 1);
    assert!(store.eligible(&verified.id, verified.revision).is_ok());
    let imported = store.import(&f.source).unwrap();
    drop(store);
    let library = f.store().library(false).unwrap();
    assert_eq!(library.summaries[&saved.id], *summary);
    assert_eq!(library.summaries[&imported.id].kind, RecordingKind::File);
    assert!(library.summaries[&imported.id].saved_at.is_some());
    assert_eq!(library.pending_training, 1);
}

#[test]
fn automatic_language_is_detected_once_and_stored_while_fixed_language_skips_detection() {
    let f = Fixture::new();
    let mut store = f.store();
    assert_eq!(store.chosen_language().unwrap(), None);
    let english = Language::parse("en").unwrap();

    let detected = store.import(&f.source).unwrap();
    let mut engine = FakeTranscriber::new().with_detected_language(Some("en"));
    let segments = store
        .transcribe(
            &detected.id,
            &mut engine,
            &LanguageChoice::Auto,
            "test",
            "auto",
        )
        .unwrap();
    assert_ne!(segments, Vec::<Segment>::new());
    assert_eq!(
        store.recording(&detected.id).unwrap().language,
        Some(english.clone())
    );

    let silent = store.import(&f.source).unwrap();
    let mut quiet = FakeTranscriber::new().with_detected_language(None);
    let segments = store
        .transcribe(
            &silent.id,
            &mut quiet,
            &LanguageChoice::Auto,
            "test",
            "quiet",
        )
        .unwrap();
    assert_eq!(segments, Vec::<Segment>::new());
    assert_eq!(store.recording(&silent.id).unwrap().language, None);
    assert!(store.prepare_transcription(&silent.id).is_err());

    let fixed = store.import(&f.source).unwrap();
    let mut korean_detector = FakeTranscriber::new();
    store
        .transcribe(
            &fixed.id,
            &mut korean_detector,
            &LanguageChoice::Fixed(english.clone()),
            "test",
            "fixed",
        )
        .unwrap();
    assert_eq!(store.recording(&fixed.id).unwrap().language, Some(english));
}

#[test]
fn training_eligibility_carries_the_recording_language_and_rejects_an_unknown_one() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let checked = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    assert_eq!(
        store
            .eligible(&checked.id, checked.revision)
            .unwrap()
            .language()
            .code(),
        "ko"
    );
    drop(store);
    let old = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    old.execute_batch("UPDATE recordings SET info=json_remove(info,'$.language')")
        .unwrap();
    drop(old);

    let store = f.store();
    let error = store.eligible(&checked.id, checked.revision).unwrap_err();
    assert!(error.contains("언어"), "{error}");
    assert!(store.next_job().unwrap().is_none());
}

#[test]
fn reopening_version_three_keeps_marks_and_transcript_rows_without_token_timing() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let legacy_mark = ErrorMark {
        id: "legacy mark".into(),
        recording_id: segment.recording_id.clone(),
        recording_revision: segment.recording_revision,
        range: SampleRange { start: 16, end: 32 },
        speaker: None,
    };
    store.save_error_mark(&legacy_mark).unwrap();
    let marked = store.segment(&segment.id).unwrap();
    drop(store);
    let old = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    old.execute_batch(
        "DROP TABLE cleanup_sources; DROP TABLE cleanup_labels; DROP TABLE recording_context;
        DROP TABLE error_mark_batches; ALTER TABLE error_marks DROP COLUMN speaker; PRAGMA user_version = 3;",
    )
    .unwrap();
    drop(old);

    let store = f.store();
    let reopened = store.segment(&marked.id).unwrap();
    assert_eq!(reopened, marked);
    assert_eq!(reopened.display_timing(), None);
    assert_eq!(
        store
            .error_mark_page(&segment.recording_id, 0)
            .unwrap()
            .marks,
        [legacy_mark]
    );
}

#[test]
fn mark_migration_preserves_verified_data_and_rejects_stale_or_invalid_inputs() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let checked = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let pending = store.import(&f.source).unwrap();
    drop(store);
    let old = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    old.execute_batch(
        "DROP TABLE cleanup_sources; DROP TABLE cleanup_labels; DROP TABLE recording_context;
         DROP TABLE error_mark_batches; DROP TABLE error_marks; PRAGMA user_version = 2;",
    )
    .unwrap();
    drop(old);
    let mut store = f.store();
    assert_eq!(store.segment(&checked.id).unwrap(), checked);
    assert!(store.eligible(&checked.id, checked.revision).is_ok());

    let mark = ErrorMark {
        id: "invalid".into(),
        recording_id: segment.recording_id.clone(),
        recording_revision: segment.recording_revision,
        range: segment.range,
        speaker: None,
    };
    for invalid in [
        ErrorMark {
            recording_id: pending.id,
            ..mark.clone()
        },
        ErrorMark {
            recording_revision: segment.recording_revision + 1,
            ..mark.clone()
        },
        ErrorMark {
            range: SampleRange {
                start: 0,
                end: pending.samples + 1,
            },
            ..mark
        },
    ] {
        assert!(store.save_error_mark(&invalid).is_err());
    }
    assert_eq!(
        store
            .error_mark_page(&segment.recording_id, 0)
            .unwrap()
            .marks,
        []
    );
    assert_eq!(store.segment(&checked.id).unwrap(), checked);
}

#[test]
fn error_mark_blocks_unchanged_latest_text_after_draft_save_and_reopen() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let edited = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::SaveDraft {
                text: "표시 당시수정한 글".into(),
            },
        ),
    )
    .unwrap();
    let mark = ErrorMark {
        id: Uuid::new_v4().to_string(),
        recording_id: edited.recording_id.clone(),
        recording_revision: edited.recording_revision,
        range: SampleRange {
            start: edited.range.start,
            end: edited.range.start + 16,
        },
        speaker: None,
    };
    store.save_error_mark(&mark).unwrap();
    let marked = store.segment(&edited.id).unwrap();
    for action in [
        Action::ConfirmCorrection,
        Action::CorrectAndConfirm {
            text: "  표시 당시수정한 글  ".into(),
        },
    ] {
        assert_eq!(
            mutate_after_playback(&mut store, &request(&marked, action)).unwrap_err(),
            seamone_core::review::Error::UnchangedErrorMarked.to_string(),
        );
    }
    let draft = mutate_after_playback(
        &mut store,
        &request(
            &marked,
            Action::SaveDraft {
                text: "  표시 당시수정한 글  ".into(),
            },
        ),
    )
    .unwrap();
    drop(store);
    let mut store = f.store();
    assert!(
        mutate_after_playback(&mut store, &request(&draft, Action::ConfirmCorrection)).is_err()
    );
    let changed_draft = mutate_after_playback(
        &mut store,
        &request(
            &draft,
            Action::SaveDraft {
                text: "표시 당시 수정한 글".into(),
            },
        ),
    )
    .unwrap();
    assert!(
        mutate_after_playback(
            &mut store,
            &request(
                &changed_draft,
                Action::CorrectAndConfirm { text: edited.text }
            )
        )
        .is_err()
    );
    assert_eq!(store.library(false).unwrap().pending_training, 0);
    let confirmed = mutate_after_playback(
        &mut store,
        &request(&changed_draft, Action::ConfirmCorrection),
    )
    .unwrap();
    assert!(store.eligible(&confirmed.id, confirmed.revision).is_ok());
}

#[test]
fn dismissing_a_repeated_error_mark_preserves_draft_and_original_ranges() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let first = ErrorMark {
        id: "first".into(),
        recording_id: segment.recording_id.clone(),
        recording_revision: segment.recording_revision,
        range: SampleRange {
            start: segment.range.start,
            end: segment.range.start + 16,
        },
        speaker: None,
    };
    store.save_error_mark(&first).unwrap();
    let marked = store.segment(&segment.id).unwrap();
    assert!(marked.needs_review());
    let draft = mutate_after_playback(
        &mut store,
        &request(
            &marked,
            Action::SaveDraft {
                text: "사용자가 고친 글".into(),
            },
        ),
    )
    .unwrap();
    let second = ErrorMark {
        id: "second".into(),
        range: SampleRange {
            start: first.range.end,
            end: first.range.end + 16,
        },
        ..first.clone()
    };
    store.save_error_mark(&second).unwrap();
    store.save_error_mark(&first).unwrap();
    let remarked = store.segment(&segment.id).unwrap();
    assert_eq!(remarked.revision, draft.revision + 1);
    assert_eq!(
        remarked.error_marked_text.as_deref(),
        Some(draft.text.as_str())
    );
    assert!(
        mutate_after_playback(&mut store, &request(&remarked, Action::ConfirmCorrection)).is_err()
    );

    let dismissed =
        mutate_after_playback(&mut store, &request(&remarked, Action::DismissErrorMark)).unwrap();
    store.save_error_mark(&second).unwrap();
    drop(store);
    let store = f.store();
    assert_eq!(store.segment(&segment.id).unwrap(), dismissed);
    assert_eq!(dismissed.error_marked_text, None);
    assert_eq!(dismissed.text, draft.text);
    assert_eq!(dismissed.machine_text, segment.machine_text);
    assert_eq!(dismissed.range, segment.range);
    assert!(dismissed.needs_correction);
    assert!(store.eligible(&dismissed.id, dismissed.revision).is_err());
    assert_eq!(store.library(false).unwrap().pending_training, 0);
    assert_eq!(
        store
            .error_mark_page(&segment.recording_id, 0)
            .unwrap()
            .marks,
        [first, second]
    );
}

#[test]
fn a_failed_mark_write_rolls_back_correction_and_allows_retry() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let mark = ErrorMark {
        id: Uuid::new_v4().to_string(),
        recording_id: segment.recording_id.clone(),
        recording_revision: segment.recording_revision,
        range: SampleRange {
            start: segment.range.start,
            end: segment.range.start + 1,
        },
        speaker: None,
    };
    let db = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_mark BEFORE INSERT ON error_marks BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    assert!(store.save_error_mark(&mark).is_err());
    assert_eq!(store.segment(&segment.id).unwrap(), segment);
    assert_eq!(
        store
            .error_mark_page(&segment.recording_id, 0)
            .unwrap()
            .marks,
        []
    );
    db.execute_batch("DROP TRIGGER fail_mark;").unwrap();
    store.save_error_mark(&mark).unwrap();
    assert!(store.segment(&segment.id).unwrap().needs_review());
}

#[test]
fn import_verify_reopen_exports_without_blocking_and_keeps_exact_snapshot() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    assert_eq!(
        store.export_text(&segment.recording_id).unwrap(),
        segment.machine_text
    );
    assert!(store.eligible(&segment.id, 1).is_err());
    assert_eq!(store.library(false).unwrap().pending_training, 0);
    let accepted = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    assert_eq!(
        accepted.verified.as_ref().unwrap().source(),
        LabelSource::Accepted
    );
    assert_eq!(store.library(false).unwrap().pending_training, 1);
    drop(store);
    let store = f.store();
    assert_eq!(store.segment(&segment.id).unwrap(), accepted);
    assert!(store.eligible(&segment.id, accepted.revision).is_ok());
}

#[test]
fn no_and_edits_are_not_labels_and_confirmation_is_invalidated_by_later_edits() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let rejected = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::No,
            },
        ),
    )
    .unwrap();
    assert!(store.next_job().unwrap().is_none());
    let draft = mutate_after_playback(
        &mut store,
        &request(
            &rejected,
            Action::SaveDraft {
                text: "네 안녕하십니까".into(),
            },
        ),
    )
    .unwrap();
    assert!(store.next_job().unwrap().is_none());
    let confirmed =
        mutate_after_playback(&mut store, &request(&draft, Action::ConfirmCorrection)).unwrap();
    let example = store.next_job().unwrap().unwrap();
    assert_eq!(example.segment(), &confirmed);
    assert_eq!(
        example.segment().verified.as_ref().unwrap().source(),
        LabelSource::Corrected
    );
    let edited = mutate_after_playback(
        &mut store,
        &request(
            &confirmed,
            Action::SaveDraft {
                text: "회의 요약 초안".into(),
            },
        ),
    )
    .unwrap();
    assert!(store.publish(&example, "candidate").is_err());
    assert!(store.eligible(&edited.id, edited.revision).is_err());
    assert_eq!(
        store.export_text(&segment.recording_id).unwrap(),
        "회의 요약 초안"
    );
}

#[test]
fn replay_is_idempotent_and_stale_or_colliding_events_fail() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let req = request(
        &segment,
        Action::Judge {
            verdict: Verdict::Yes,
        },
    );
    let playbacks = crate::playback_evidence::Playbacks::fake();
    let reply = playbacks
        .prepare_review(&store, &segment.id, segment.revision)
        .unwrap();
    playbacks.finish(&reply.session).unwrap();
    let accepted = store
        .mutate(
            playbacks
                .authorize_review(&req, Some(&reply.session))
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        store
            .mutate(
                playbacks
                    .authorize_review(&req, Some(&reply.session))
                    .unwrap()
            )
            .unwrap(),
        accepted
    );
    assert_eq!(store.library(false).unwrap().pending_training, 1);
    let mut collision = req.clone();
    collision.action = Action::Judge {
        verdict: Verdict::No,
    };
    assert!(
        store
            .mutate(
                playbacks
                    .authorize_review(&collision, Some(&reply.session))
                    .unwrap()
            )
            .is_err()
    );
    let mut second = f.store();
    assert!(
        mutate_after_playback(
            &mut second,
            &request(
                &segment,
                Action::SaveDraft {
                    text: "오래된 수정".into()
                }
            )
        )
        .unwrap_err()
        .contains("다른 수정본")
    );
    assert_eq!(second.segment(&segment.id).unwrap(), accepted);
}

#[test]
fn queue_and_verified_snapshot_roll_back_together() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let other = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    other.execute_batch("CREATE TRIGGER fail_queue BEFORE INSERT ON training_queue BEGIN SELECT RAISE(ABORT, 'disk full simulation'); END;").unwrap();
    assert!(
        mutate_after_playback(
            &mut store,
            &request(
                &segment,
                Action::Judge {
                    verdict: Verdict::Yes
                }
            )
        )
        .is_err()
    );
    assert_eq!(store.segment(&segment.id).unwrap(), segment);
    assert_eq!(store.library(false).unwrap().pending_training, 0);
}

#[test]
fn pending_queue_recovers_and_publication_rechecks_source() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let accepted = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    store.next_job().unwrap().unwrap();
    drop(store);
    let connection = rusqlite::Connection::open(f.root.join("app/seamone.sqlite3")).unwrap();
    connection
        .execute(
            "UPDATE training_queue SET lease_until=0 WHERE status='running'",
            [],
        )
        .unwrap();
    let mut store = f.store();
    let recovered = store.next_job().unwrap().unwrap();
    assert_eq!(recovered.segment(), &accepted);
    fs::remove_file(store.audio.existing_path(&segment.recording_id).unwrap()).unwrap();
    assert!(store.publish(&recovered, "adapter").is_err());
    store.defer_job(&recovered).unwrap();
    assert!(store.next_job().unwrap().is_none());
}

#[test]
fn playback_is_exact_truncated_range_and_rejects_zero_or_out_of_bounds() {
    let f = Fixture::new();
    let (store, segment) = f.transcribed();
    let bytes = store
        .audio
        .range_wav(
            &segment.recording_id,
            SampleRange { start: 31, end: 47 },
            16_000,
        )
        .unwrap();
    let mut reader = hound::WavReader::new(Cursor::new(bytes)).unwrap();
    assert_eq!(reader.spec(), canonical_spec());
    assert_eq!(reader.duration(), 16);
    assert_eq!(
        reader
            .samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        (31..47).collect::<Vec<i16>>()
    );
    for range in [
        SampleRange { start: 0, end: 0 },
        SampleRange {
            start: 0,
            end: 16_001,
        },
    ] {
        assert!(
            store
                .audio
                .range_wav(&segment.recording_id, range, 16_000)
                .is_err()
        );
    }
    assert!(store.audio.path("../../etc/passwd").is_err());
}

#[test]
fn modified_audio_prevents_confirmation_and_training() {
    let f = Fixture::new();
    let (mut store, segment) = f.transcribed();
    let accepted = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    fs::write(
        store.audio.existing_path(&segment.recording_id).unwrap(),
        b"changed",
    )
    .unwrap();
    assert!(store.eligible(&accepted.id, accepted.revision).is_err());
    assert!(store.next_job().unwrap().is_none());
}

#[test]
fn identical_save_preserves_verification_and_claimed_job() {
    let f = Fixture::new();
    let (mut store, s) = f.transcribed();
    let accepted = mutate_after_playback(
        &mut store,
        &request(
            &s,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let example = store.next_job().unwrap().unwrap();
    let saved = mutate_after_playback(
        &mut store,
        &request(
            &accepted,
            Action::SaveDraft {
                text: accepted.text.clone(),
            },
        ),
    )
    .unwrap();
    assert_eq!(saved, accepted);
    store.publish(&example, "candidate").unwrap();
    assert_eq!(store.library(false).unwrap().pending_training, 0);
}

#[test]
fn edited_and_invalidated_segments_remain_in_correction_workflow() {
    use seamone_core::review_flow::{ReviewFlow, ReviewMode};
    let f = Fixture::new();
    let (mut store, s) = f.transcribed();
    let draft = mutate_after_playback(
        &mut store,
        &request(
            &s,
            Action::SaveDraft {
                text: "수정한 글".into(),
            },
        ),
    )
    .unwrap();
    assert_eq!(draft.verdict, None, "편집은 No 판정을 만들지 않는다");
    let invalidated =
        mutate_after_playback(&mut store, &request(&draft, Action::Invalidate)).unwrap();
    assert!(invalidated.needs_correction);
    let mut flow = ReviewFlow::default();
    flow.start(ReviewMode::Correction, std::slice::from_ref(&invalidated));
    assert_eq!(flow.remaining(), 1);
    let confirmed = mutate_after_playback(
        &mut store,
        &request(&invalidated, Action::ConfirmCorrection),
    )
    .unwrap();
    assert!(store.eligible(&confirmed.id, confirmed.revision).is_ok());
    let invalidated =
        mutate_after_playback(&mut store, &request(&confirmed, Action::Invalidate)).unwrap();
    flow.start(ReviewMode::Correction, &[invalidated]);
    assert_eq!(flow.remaining(), 1);
}

#[test]
fn after_listening_a_changed_source_can_be_rejected_but_cannot_be_accepted() {
    let fixture = Fixture::new();
    let (store, segment) = fixture.transcribed();
    let path = store.audio.existing_path(&segment.recording_id).unwrap();
    let state = crate::LibraryService::new(store);
    let playback = state.playback(&segment.id, segment.revision).unwrap();
    let yes = request(
        &segment,
        Action::Judge {
            verdict: Verdict::Yes,
        },
    );
    let no = request(
        &segment,
        Action::Judge {
            verdict: Verdict::No,
        },
    );

    assert!(state.review(&no, Some(&playback.session)).is_err());
    state.listening.finish(&playback.session).unwrap();
    fs::write(path, b"changed recording").unwrap();

    assert_eq!(
        state.review(&yes, Some(&playback.session)).unwrap_err(),
        seamone_core::review::Error::MissingSource.to_string()
    );
    let rejected = state.review(&no, Some(&playback.session)).unwrap();
    assert_eq!(rejected.verdict, Some(Verdict::No));
    assert!(rejected.verified.is_none());
    assert_eq!(state.review(&no, None).unwrap(), rejected);
    assert_eq!(
        state
            .store()
            .unwrap()
            .library(false)
            .unwrap()
            .pending_training,
        0
    );
}

#[test]
fn neither_correction_can_confirm_a_changed_recording_with_completed_playback() {
    let fixture = Fixture::new();
    let (store, segment) = fixture.transcribed();
    let path = store.audio.existing_path(&segment.recording_id).unwrap();
    let state = crate::LibraryService::new(store);
    let draft = state
        .review(
            &request(
                &segment,
                Action::SaveDraft {
                    text: "고쳐 쓴 말".into(),
                },
            ),
            None,
        )
        .unwrap();
    let playback = state.playback(&draft.id, draft.revision).unwrap();
    state.listening.finish(&playback.session).unwrap();
    fs::write(path, b"changed recording").unwrap();

    for action in [
        Action::ConfirmCorrection,
        Action::CorrectAndConfirm {
            text: "다시 고친 말".into(),
        },
    ] {
        assert_eq!(
            state
                .review(&request(&draft, action), Some(&playback.session))
                .unwrap_err(),
            seamone_core::review::Error::MissingSource.to_string()
        );
    }
    assert_eq!(state.store().unwrap().segment(&draft.id).unwrap(), draft);
}

#[test]
fn unreadable_source_is_retryable_and_recovers_without_reconfirming() {
    let f = Fixture::new();
    let (mut store, s) = f.transcribed();
    let saved = mutate_after_playback(
        &mut store,
        &request(
            &s,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let path = store.audio.existing_path(&s.recording_id).unwrap();
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(store.next_job().unwrap().is_none());
    assert!(
        store.next_job().unwrap().is_none(),
        "모든 원본이 없을 때도 반복문이 끝난다"
    );
    assert_eq!(store.library(false).unwrap().retry_training, 1);
    assert_eq!(store.segment(&s.id).unwrap(), saved);
    fs::write(path, bytes).unwrap();
    let example = store.next_job().unwrap().unwrap();
    assert_eq!(example.segment(), &saved);
    assert_eq!(store.library(false).unwrap().retry_training, 0);
}

#[test]
fn another_store_cannot_reset_or_publish_an_active_claim() {
    let f = Fixture::new();
    let (mut first, s) = f.transcribed();
    mutate_after_playback(
        &mut first,
        &request(
            &s,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let example = first.next_job().unwrap().unwrap();
    let mut second = f.store();
    assert!(second.next_job().unwrap().is_none());
    assert!(second.publish(&example, "foreign-owner").is_err());
    first.publish(&example, "owner-output").unwrap();
}

#[test]
fn two_connections_return_only_one_successful_claim() {
    use std::sync::{Arc, Barrier};
    let f = Fixture::new();
    let (mut store, s) = f.transcribed();
    mutate_after_playback(
        &mut store,
        &request(
            &s,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let handles = (0..2)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            let root = f.root.join("app");
            std::thread::spawn(move || {
                let store = Store::open(&root).unwrap();
                barrier.wait();
                store.next_job().unwrap()
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        handles
            .into_iter()
            .filter_map(|h| h.join().unwrap())
            .count(),
        1,
        "store::Store::next_job에서 확인된 revision의 claim을 한 연결만 획득해야 한다"
    );
}

#[test]
fn concurrent_updates_and_replayed_events_use_durable_cas() {
    use std::sync::{Arc, Barrier};
    let f = Fixture::new();
    let (_store, s) = f.transcribed();
    let req = request(
        &s,
        Action::SaveDraft {
            text: "두 번 온 같은 초안".into(),
        },
    );
    let barrier = Arc::new(Barrier::new(2));
    let handles = (0..2)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            let root = f.root.join("app");
            let req = req.clone();
            std::thread::spawn(move || {
                let mut store = Store::open(&root).unwrap();
                barrier.wait();
                mutate_after_playback(&mut store, &req).unwrap()
            })
        })
        .collect::<Vec<_>>();
    let saved = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(saved[0], saved[1]);
    assert_eq!(saved[0].revision, 2);
    let mut first = f.store();
    let mut second = f.store();
    let next = request(
        &saved[0],
        Action::SaveDraft {
            text: "먼저 저장".into(),
        },
    );
    mutate_after_playback(&mut first, &next).unwrap();
    let stale = request(&saved[0], Action::Invalidate);
    assert!(
        mutate_after_playback(&mut second, &stale)
            .unwrap_err()
            .contains("다른 수정본")
    );
}

#[test]
fn a_retry_after_reopening_preserves_other_drafts_and_the_pending_wav() {
    let fixture = Fixture::new();
    let (store, first) = fixture.transcribed();
    let service = crate::LibraryService::new(store);
    let draft = service
        .review(
            &request(
                &first,
                Action::SaveDraft {
                    text: "첫 회의 수정 초안".into(),
                },
            ),
            None,
        )
        .unwrap();
    drop(service);

    let mut store = fixture.store();
    let second = store.import(&fixture.source).unwrap();
    assert_ne!(second.id, first.recording_id);
    let path = store.audio.existing_path(&second.id).unwrap();
    let original = crate::audio::digest(&path).unwrap();
    let mut missing = FakeTranscriber::new().with_unavailable_model("시험 모델 누락");
    let error = store
        .transcribe(
            &second.id,
            &mut missing,
            &LanguageChoice::Auto,
            "test",
            "missing",
        )
        .unwrap_err();
    assert!(error.contains("시험 모델 누락"), "{error}");
    drop(store);

    let mut reopened = fixture.store();
    assert_eq!(reopened.recording(&second.id).unwrap(), second);
    assert_eq!(
        reopened.segments(&second.id).unwrap(),
        Vec::<Segment>::new()
    );
    assert_eq!(reopened.segment(&first.id).unwrap(), draft);
    let mut ready = FakeTranscriber::new().with_texts(vec!["둘째 회의".into()]);
    let result = reopened
        .transcribe(
            &second.id,
            &mut ready,
            &LanguageChoice::Auto,
            "test",
            "ready",
        )
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].text, "둘째 회의");
    drop(reopened);

    let saved = fixture.store();
    assert_eq!(crate::audio::digest(&path).unwrap(), original);
    assert_eq!(saved.segments(&second.id).unwrap(), result);
    assert!(saved.prepare_transcription(&second.id).is_err());
    assert!(saved.prepare_transcription(&first.recording_id).is_err());
    assert_eq!(saved.segment(&first.id).unwrap(), draft);
    assert_eq!(draft.machine_text, first.machine_text);
    assert_eq!(draft.text, "첫 회의 수정 초안");
    assert!(draft.verified.is_none());
    assert!(result[0].verified.is_none());
    let page = saved.library(true).unwrap();
    assert_eq!(page.recordings.len(), 2);
    assert_eq!(page.pending_training, 0);
    assert!(saved.eligible(&draft.id, draft.revision).is_err());
    assert!(saved.eligible(&result[0].id, result[0].revision).is_err());
    let service = crate::LibraryService::new(saved);
    let accept = request(
        &result[0],
        Action::Judge {
            verdict: Verdict::Yes,
        },
    );
    assert!(service.review(&accept, None).is_err());
    let playback = service.playback(&result[0].id, result[0].revision).unwrap();
    assert!(service.review(&accept, Some(&playback.session)).is_err());
    assert_eq!(
        service
            .store()
            .unwrap()
            .library(true)
            .unwrap()
            .pending_training,
        0
    );
    service.listening.finish(&playback.session).unwrap();
    let confirmed = service.review(&accept, Some(&playback.session)).unwrap();
    drop(service);
    let reopened = fixture.store();
    assert_eq!(reopened.library(true).unwrap().pending_training, 1);
    assert!(reopened.eligible(&confirmed.id, confirmed.revision).is_ok());
    assert!(reopened.eligible(&draft.id, draft.revision).is_err());
}

#[test]
fn inference_commit_is_atomic_even_for_a_silent_zero_segment_result() {
    let f = Fixture::new();
    let mut first = f.store();
    let info = first.import(&f.source).unwrap();
    let mut second = f.store();
    let (started_first, _) = first.prepare_transcription(&info.id).unwrap();
    let (started_second, _) = second.prepare_transcription(&info.id).unwrap();
    first
        .commit_transcription(
            &started_first,
            Vec::new(),
            "test",
            "silent",
            Language::parse("ko").ok(),
        )
        .unwrap();
    assert!(
        second
            .commit_transcription(
                &started_second,
                vec![seamone_core::TranscriptSegment::new(0, 100, "중복")],
                "test",
                "duplicate",
                Language::parse("ko").ok()
            )
            .is_err()
    );
    assert_eq!(first.segments(&info.id).unwrap(), Vec::<Segment>::new());
    assert!(second.prepare_transcription(&info.id).is_err());
    let info = first.import(&f.source).unwrap();
    let (one, _) = first.prepare_transcription(&info.id).unwrap();
    let (two, _) = second.prepare_transcription(&info.id).unwrap();
    first
        .commit_transcription(
            &one,
            vec![seamone_core::TranscriptSegment::new(0, 100, "한 번만")],
            "test",
            "fixture",
            Language::parse("ko").ok(),
        )
        .unwrap();
    assert!(
        second
            .commit_transcription(
                &two,
                Vec::new(),
                "test",
                "duplicate",
                Language::parse("ko").ok()
            )
            .is_err()
    );
    assert_eq!(first.segments(&info.id).unwrap().len(), 1);
}

#[test]
fn one_listen_correction_atomically_stores_edited_text_and_verified_snapshot() {
    use crate::LibraryService;
    let f = Fixture::new();
    let (mut store, s) = f.transcribed();
    let rejected = mutate_after_playback(
        &mut store,
        &request(
            &s,
            Action::Judge {
                verdict: Verdict::No,
            },
        ),
    )
    .unwrap();
    let state = LibraryService::new(store);
    let playback = state.playback(&rejected.id, rejected.revision).unwrap();
    state.listening.finish(&playback.session).unwrap();
    let action = request(
        &rejected,
        Action::CorrectAndConfirm {
            text: "한 번 듣고 고친 말 그대로".into(),
        },
    );
    let saved = state.review(&action, Some(&playback.session)).unwrap();
    assert_eq!(saved.text, "한 번 듣고 고친 말 그대로");
    let label = saved.verified.as_ref().unwrap();
    assert_eq!(label.text(), saved.text);
    assert_eq!(label.revision(), saved.revision);
    assert_eq!(label.source(), LabelSource::Corrected);
    assert!(
        state
            .store()
            .unwrap()
            .eligible(&saved.id, saved.revision)
            .is_ok()
    );
    let draft = state
        .review(
            &request(
                &saved,
                Action::SaveDraft {
                    text: "뒤에 바뀐 초안".into(),
                },
            ),
            None,
        )
        .unwrap();
    let confirm = request(
        &draft,
        Action::CorrectAndConfirm {
            text: "오래된 재생으로 확인".into(),
        },
    );
    assert!(state.review(&confirm, Some(&playback.session)).is_err());
    assert!(
        state
            .store()
            .unwrap()
            .segment(&draft.id)
            .unwrap()
            .verified
            .is_none()
    );
}

#[test]
fn unchanged_no_and_whitespace_edits_require_explicit_reset_then_binary_review() {
    let f = Fixture::new();
    let (mut store, s) = f.transcribed();
    let no = mutate_after_playback(
        &mut store,
        &request(
            &s,
            Action::Judge {
                verdict: Verdict::No,
            },
        ),
    )
    .unwrap();
    assert!(mutate_after_playback(&mut store, &request(&no, Action::ConfirmCorrection)).is_err());
    assert!(
        mutate_after_playback(
            &mut store,
            &request(
                &no,
                Action::CorrectAndConfirm {
                    text: format!("  {} \n", no.machine_text)
                }
            )
        )
        .is_err()
    );
    assert_eq!(store.library(false).unwrap().pending_training, 0);
    let draft = mutate_after_playback(
        &mut store,
        &request(
            &no,
            Action::SaveDraft {
                text: format!(" {} ", no.machine_text),
            },
        ),
    )
    .unwrap();
    assert!(
        mutate_after_playback(&mut store, &request(&draft, Action::ConfirmCorrection)).is_err()
    );
    let reset = mutate_after_playback(&mut store, &request(&draft, Action::Invalidate)).unwrap();
    assert_eq!(reset.verdict, None);
    assert!(!reset.needs_correction);
    assert_eq!(reset.text, reset.machine_text);
    assert!(reset.verified.is_none());
    assert_eq!(store.library(false).unwrap().pending_training, 0);
    let accepted = mutate_after_playback(
        &mut store,
        &request(
            &reset,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    assert!(store.eligible(&accepted.id, accepted.revision).is_ok());
    assert_eq!(accepted.verified.unwrap().source(), LabelSource::Accepted);
}

struct TestTrainer<F>(F);
impl<F> crate::training::LocalTrainer for TestTrainer<F>
where
    F: FnMut(&seamone_core::review::EligibleExample, &[f32]) -> Result<String, String> + Send,
{
    fn train(
        &mut self,
        example: &seamone_core::review::EligibleExample,
        audio: &[f32],
    ) -> Result<String, String> {
        self.0(example, audio)
    }
}

#[test]
fn foreground_work_defers_a_candidate_and_source_failure_is_retryable() {
    use crate::training::{Foreground, run_next};
    use std::sync::{Arc, Mutex};
    let f = Fixture::new();
    let (mut store, s) = f.transcribed();
    mutate_after_playback(
        &mut store,
        &request(
            &s,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let source = store.audio.existing_path(&s.recording_id).unwrap();
    let original = fs::read(&source).unwrap();
    let store = Mutex::new(store);
    let foreground = Arc::new(Foreground::default());
    let activity = Arc::clone(&foreground);
    let mut preempted = TestTrainer(
        move |_: &seamone_core::review::EligibleExample, audio: &[f32]| {
            assert_eq!(audio.len(), 16_000);
            let _work = activity.enter();
            Ok("test-only-candidate".into())
        },
    );
    assert!(!run_next(&store, &foreground, &mut preempted).unwrap());
    assert_eq!(
        store
            .lock()
            .unwrap()
            .library(false)
            .unwrap()
            .pending_training,
        1
    );
    let mut removed_source = TestTrainer(
        move |_: &seamone_core::review::EligibleExample, _: &[f32]| {
            fs::remove_file(&source).unwrap();
            Ok("test-only-candidate".into())
        },
    );
    assert!(run_next(&store, &foreground, &mut removed_source).is_err());
    assert_eq!(
        store.lock().unwrap().library(false).unwrap().retry_training,
        1
    );
    let path = store.lock().unwrap().audio.path(&s.recording_id).unwrap();
    fs::write(path, original).unwrap();
    let mut ready = TestTrainer(|_: &seamone_core::review::EligibleExample, _: &[f32]| {
        Ok("test-only-candidate".into())
    });
    assert!(run_next(&store, &foreground, &mut ready).unwrap());
    assert_eq!(
        store
            .lock()
            .unwrap()
            .library(false)
            .unwrap()
            .pending_training,
        0
    );
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
#[test]
#[ignore = "requires offline official Whisper small model and a public Korean WAV"]
fn real_desktop_path() {
    use crate::{LibraryService, inference};
    let f = Fixture::new();
    let model =
        PathBuf::from(std::env::var("SEAMONE_WHISPER_MODEL").expect("SEAMONE_WHISPER_MODEL"));
    let wav = PathBuf::from(std::env::var("SEAMONE_TEST_WAV").expect("SEAMONE_TEST_WAV"));
    let mut store = f.store();
    let info = store.import(&wav).unwrap();
    let state = LibraryService::new(store);
    inference::select(&state, &model).unwrap();
    let segments = inference::transcribe(&state, &info.id).unwrap();
    let language = state.store().unwrap().recording(&info.id).unwrap().language;
    assert_eq!(language.as_ref().map(Language::code), Some("ko"));
    assert_ne!(segments, Vec::<Segment>::new());
    assert!(segments.iter().all(|s| !s.machine_text.trim().is_empty()));
    let s = segments
        .iter()
        .find(|line| line.display_timing().is_some_and(|spans| spans.len() > 1))
        .unwrap_or_else(|| panic!("Whisper small returned no aligned text groups: {segments:?}"));
    let old_playback = state.playback(&s.id, s.revision).unwrap();
    state.listening.finish(&old_playback.session).unwrap();
    let middle = s.range.start + (s.range.end - s.range.start) / 2;
    let mark = ErrorMark {
        id: Uuid::new_v4().to_string(),
        recording_id: info.id.clone(),
        recording_revision: info.revision,
        range: SampleRange {
            start: s.range.start,
            end: middle,
        },
        speaker: None,
    };
    let marked = {
        let mut store = state.store().unwrap();
        let preview = store
            .audio
            .range_wav(&info.id, mark.range, info.samples)
            .unwrap();
        assert_eq!(
            u64::from(
                hound::WavReader::new(Cursor::new(preview))
                    .unwrap()
                    .duration()
            ),
            middle - s.range.start
        );
        store.save_error_mark(&mark).unwrap();
        let marked = store.segment(&s.id).unwrap();
        assert!(marked.needs_review());
        assert!(store.eligible(&marked.id, marked.revision).is_err());
        marked
    };
    let draft = state
        .review(
            &request(
                &marked,
                Action::SaveDraft {
                    text: "통합시험용 수정본".into(),
                },
            ),
            None,
        )
        .unwrap();
    assert!(draft.display_timing().is_none());
    let confirm = request(&draft, Action::ConfirmCorrection);
    assert!(state.review(&confirm, None).is_err());
    assert!(state.review(&confirm, Some(&old_playback.session)).is_err());
    let playback = state.playback(&draft.id, draft.revision).unwrap();
    assert!(state.review(&confirm, Some(&playback.session)).is_err());

    state.listening.finish(&playback.session).unwrap();
    let confirmed = state.review(&confirm, Some(&playback.session)).unwrap();
    assert!(
        state
            .store()
            .unwrap()
            .eligible(&confirmed.id, confirmed.revision)
            .is_ok()
    );
    drop(state);
    let store = f.store();
    let reopened = store.segment(&confirmed.id).unwrap();
    assert_eq!(reopened, confirmed);
    assert_eq!(reopened.machine_timing, s.machine_timing);
    assert!(reopened.display_timing().is_none());
    assert_eq!(
        store.error_mark_page(&info.id, 0).unwrap().marks,
        vec![mark]
    );
    println!(
        "canonical import -> real Whisper small with multiple DTW text spans -> range preview -> error mark -> full revision playback -> explicit confirmation -> eligible -> reopen passed (simulated review, no training)"
    );

    #[cfg(unix)]
    assert_replaced_model_is_rejected(&f, &model, &info.id);
}

#[cfg(all(
    unix,
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
fn assert_replaced_model_is_rejected(f: &Fixture, model: &std::path::Path, recording_id: &str) {
    use crate::{LibraryService, inference};
    let selected = f.root.join("selected-model.bin");
    std::os::unix::fs::symlink(model, &selected).unwrap();
    let state = LibraryService::new(f.store());
    inference::select(&state, &selected).unwrap();
    fs::remove_file(&selected).unwrap();
    fs::write(&selected, b"replaced model bytes").unwrap();
    let error = inference::transcribe(&state, recording_id).unwrap_err();
    assert!(error.contains("SHA-256"));
}

#[test]
fn interrupted_batches_are_discarded_then_reloaded_once_and_invalidated_by_an_edit() {
    use crate::training::{Foreground, run_candidate};
    use std::sync::{Arc, Mutex};
    let fixture = Fixture::new();
    let (mut store, original) = fixture.transcribed();
    let saved = mutate_after_playback(
        &mut store,
        &request(
            &original,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let example = store.eligible(&saved.id, saved.revision).unwrap();
    let store = Mutex::new(store);
    let activity = Arc::new(Foreground::default());
    assert!(
        !run_candidate(&store, &activity, |_, _, interrupted| {
            assert!(store.try_lock().is_ok());
            assert!(!interrupted());
            drop(activity.enter());
            assert!(interrupted());
            Ok(Some(vec![42]))
        })
        .unwrap()
    );
    assert!(store.lock().unwrap().candidate(&example).unwrap().is_none());
    drop(store);
    let store = Mutex::new(fixture.store());
    assert!(run_candidate(&store, &activity, |_, _, _| Ok(Some(vec![2, 3]))).unwrap());
    assert!(!run_candidate(&store, &activity, |_, _, _| unreachable!()).unwrap());
    drop(store);
    let mut reopened = fixture.store();
    assert_eq!(reopened.candidate(&example).unwrap(), Some(vec![2, 3]));
    let draft = mutate_after_playback(
        &mut reopened,
        &request(
            &saved,
            Action::SaveDraft {
                text: "교정 중".to_string(),
            },
        ),
    )
    .unwrap();
    assert!(reopened.candidate(&example).is_err());
    assert!(reopened.next_job().unwrap().is_none());
    let confirmed =
        mutate_after_playback(&mut reopened, &request(&draft, Action::ConfirmCorrection)).unwrap();
    let next = reopened.next_job().unwrap().unwrap();
    assert_eq!(next.segment(), &confirmed);
    assert!(reopened.candidate(&next).unwrap().is_none());
    reopened.publish_candidate(&next, &[5, 6]).unwrap();
    assert_eq!(reopened.candidate(&next).unwrap(), Some(vec![5, 6]));
}

#[test]
fn failed_adapter_save_does_not_complete_the_claim() {
    let fixture = Fixture::new();
    let (mut store, segment) = fixture.transcribed();
    mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let example = store.next_job().unwrap().unwrap();
    assert!(store.publish_candidate(&example, &[]).is_err());
    assert_eq!(store.library(false).unwrap().pending_training, 1);
    store.publish_candidate(&example, &[7]).unwrap();
    assert_eq!(store.candidate(&example).unwrap(), Some(vec![7]));
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
#[test]
#[ignore = "requires pinned FLEURS Korean training fixture and official Whisper small GGML"]
fn verified_fleurs_automatically_trains_a_reloadable_local_adapter() {
    run_fleurs(false);
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
#[test]
#[ignore = "requires pinned public FLEURS, Whisper small GGML and the Flower trial environment"]
fn secure_fleurs_three_device_round() {
    run_fleurs(true);
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
fn run_fleurs(secure_round: bool) {
    use crate::{LibraryService, inference};
    use sha2::{Digest, Sha256};
    use std::time::{Duration, Instant};

    let fixture = Fixture::new();
    let model = PathBuf::from(std::env::var_os("SEAMONE_WHISPER_MODEL").unwrap());
    let folder = PathBuf::from(std::env::var_os("SEAMONE_TRAINING_FIXTURE").unwrap());
    let wav = folder.join("fixture.wav");
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join("fixture.json")).unwrap()).unwrap();
    assert_eq!(manifest["split"], "train");
    assert_eq!(manifest["source"], "google/fleurs:ko_kr");
    assert_eq!(
        crate::audio::digest(&wav).unwrap(),
        "a6e728d39859d2a1cefc61de8fbb1cb69284fd7f787a71ada549707e726b6d0e"
    );
    let label = manifest["text"].as_str().unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(label.as_bytes())),
        "65bd47b86b42aa804241751f0c82cc83670c6ca7cd3c06b58a7a6394eb317966"
    );
    let mut store = fixture.store();
    let info = store.import(&wav).unwrap();
    let segment = store
        .commit_transcription(
            &info,
            vec![seamone_core::TranscriptSegment {
                start_ms: 0,
                end_ms: info.samples.div_ceil(16),
                text: "검수 전".into(),
                timing: None,
                speaker: None,
            }],
            "fixture",
            seamone_asr::SMALL_SHA256,
            Language::parse("ko").ok(),
        )
        .unwrap()
        .remove(0);
    let service = LibraryService::new(store);
    inference::select(&service, &model).unwrap();
    let draft = service
        .review(
            &request(&segment, Action::SaveDraft { text: label.into() }),
            None,
        )
        .unwrap();
    assert_eq!(
        service
            .store()
            .unwrap()
            .library(true)
            .unwrap()
            .pending_training,
        0
    );
    let confirm = request(&draft, Action::ConfirmCorrection);
    assert!(service.review(&confirm, None).is_err());
    let playback = service.playback(&draft.id, draft.revision).unwrap();
    service.listening.finish(&playback.session).unwrap();
    let verified = service.review(&confirm, Some(&playback.session)).unwrap();
    let example = service
        .store()
        .unwrap()
        .eligible(&verified.id, verified.revision)
        .unwrap();
    let started = Instant::now();
    let bytes = loop {
        if let Some(bytes) = service.store().unwrap().candidate(&example).unwrap() {
            break bytes;
        }
        assert_eq!(
            service
                .store()
                .unwrap()
                .library(true)
                .unwrap()
                .retry_training,
            0
        );
        assert!(started.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(100));
    };
    drop(service);
    let reopened = fixture.store();
    assert_eq!(
        reopened.candidate(&example).unwrap().as_deref(),
        Some(bytes.as_slice())
    );
    assert!(reopened.next_job().unwrap().is_none());
    check_local_noise(&fixture, &reopened, &example, &bytes, secure_round);
    assert_eq!(
        crate::audio::digest(&model).unwrap(),
        seamone_asr::SMALL_SHA256
    );
    println!(
        "FLEURS, simulated playback, automatic CPU update in {:?}, {} bytes, {:x}",
        started.elapsed(),
        bytes.len(),
        Sha256::digest(&bytes)
    );
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
fn check_local_round(store: &Store, bytes: &[u8]) -> seamone_client::Offer {
    use crate::{store::public_trial::now, training::output::Trained};
    use sha2::{Digest, Sha256};
    let trained = Trained::decode(bytes).unwrap();
    assert_eq!(trained.encode(), bytes);
    let update = trained.current(store).unwrap();
    let model_key = update.model();
    assert_eq!(
        model_key.adapter_layout,
        <[u8; 32]>::from(Sha256::digest(
            b"seamone/whisper-small/output-paired-v1/r4/f32le/"
        ))
    );
    assert_eq!(
        model_key.base.map(|b| format!("{b:02x}")).concat(),
        seamone_asr::SMALL_SHA256
    );
    let offer = seamone_client::Offer {
        key: seamone_client::RoundKey {
            model: model_key,
            round: 7,
        },
        coefficients: 207_460_u32.try_into().unwrap(),
        participants: 3_u32.try_into().unwrap(),
        expires_at_unix_seconds: now() + 3_600,
    };
    let round = seamone_client::AcceptedRound::accept(
        model_key,
        seamone_asr::OutputAdapter::COEFFICIENT_COUNT,
        offer,
        now(),
    )
    .unwrap();
    let pending = round.prepare(offer, update, now()).unwrap();
    assert_eq!(pending.coefficients(), trained.adapter().coefficients());
    assert_eq!(pending.offer(), offer);
    println!(
        "Local round {}: {} coefficients ready for protection",
        offer.key.round,
        pending.coefficients().len()
    );
    offer
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
fn check_local_noise(
    fixture: &Fixture,
    store: &Store,
    example: &seamone_core::review::EligibleExample,
    bytes: &[u8],
    secure_round: bool,
) {
    use crate::store::public_trial::{
        Device, Trial, Withheld, check_public_mean, harmful_adapters, now, trained_here,
    };
    use seamone_client::outbox::Seat;
    let offer = check_local_round(store, bytes);
    let outbox = fixture.root.join("outbox");
    let device = Device {
        store,
        example,
        outbox: &outbox,
    };
    let seat = Seat {
        slot: 1,
        session: [3; 32],
    };
    let sample = || {
        let mut withheld = Withheld::repairable();
        Trial::sample_verified(device, offer, seat, &mut withheld, now())
    };
    let mut trial = sample().unwrap();
    let mut first = Vec::new();
    let failed = trial.with_local_input(store, offer, 1, now, |input| {
        first.extend_from_slice(input);
        Err("interrupted".into())
    });
    assert_eq!(failed, Err("interrupted".into()));
    assert_eq!(first.len(), 207_460);
    check_numeric_error(bytes, &first);
    drop(trial);
    let mut trial = sample().unwrap();
    trial
        .with_local_input(&fixture.store(), offer, 1, now, |input| {
            assert_eq!(input, first);
            Ok(())
        })
        .unwrap();
    for harmful in harmful_adapters() {
        let target = Fixture::new();
        let harmful = trained_here(store, &harmful);
        let (store, example) = public_replica(&target, store, example, &harmful);
        let device = Device {
            store: &store,
            example: &example,
            outbox: &target.root.join("outbox"),
        };
        let mut withheld = Withheld::repairable();
        let refused = Trial::sample_verified(device, offer, seat, &mut withheld, now()).err();
        assert!(refused.unwrap().contains("Regressed"));
        assert!(!device.outbox.exists());
    }
    let revoke = || {
        let mut editor = fixture.store();
        mutate_after_playback(&mut editor, &request(example.segment(), Action::Invalidate))
            .unwrap();
    };
    if secure_round {
        let left = Fixture::new();
        let right = Fixture::new();
        let (first, first_example) = public_replica(&left, store, example, bytes);
        let (third, third_example) = public_replica(&right, store, example, bytes);
        let first = Device {
            store: &first,
            example: &first_example,
            outbox: &left.root.join("outbox"),
        };
        let third = Device {
            store: &third,
            example: &third_example,
            outbox: &right.root.join("outbox"),
        };
        check_public_mean([first, device, third], offer, revoke);
    } else {
        revoke();
    }
    assert!(
        trial
            .with_local_input(store, offer, 1, now, |_| unreachable!())
            .is_err()
    );
    assert!(sample().is_err());
    println!("Noisy device input reused after retry, revocation blocked local handoff");
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
fn public_replica(
    target: &Fixture,
    original: &Store,
    example: &seamone_core::review::EligibleExample,
    bytes: &[u8],
) -> (Store, seamone_core::review::EligibleExample) {
    let mut store = target.store();
    let segment = example.segment();
    let wav = original.audio.existing_path(&segment.recording_id).unwrap();
    let info = store.import(&wav).unwrap();
    let label = segment.verified.as_ref().unwrap().text();
    let copy = store
        .commit_transcription(
            &info,
            vec![seamone_core::TranscriptSegment {
                start_ms: 0,
                end_ms: info.samples.div_ceil(16),
                text: label.to_owned(),
                timing: None,
                speaker: None,
            }],
            "fixture",
            seamone_asr::SMALL_SHA256,
            Language::parse("ko").ok(),
        )
        .unwrap()
        .remove(0);
    mutate_after_playback(
        &mut store,
        &request(
            &copy,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let job = store.next_job().unwrap().unwrap();
    store.publish_candidate(&job, bytes).unwrap();
    (store, job)
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
fn check_numeric_error(bytes: &[u8], sampled: &[i32]) {
    use seamone_client::contribution::{RADIUS, UNITS};
    let trained = crate::training::output::Trained::decode(bytes).unwrap();
    let values = trained.adapter().coefficients();
    assert_eq!(values.len(), sampled.len());
    let norm = values.iter().fold(0.0_f64, |n, &x| n.hypot(f64::from(x)));
    let units = f64::from(UNITS);
    let clipped = norm.min(f64::from(RADIUS) / units);
    let mut error = 0.0_f64;
    let mut rounded = 0.0_f64;
    for (&x, &y) in values.iter().zip(sampled) {
        let expected = f64::from(x) * (clipped / norm);
        let actual = f64::from(y) / units;
        assert!((actual - expected).abs() <= 33.0 / units);
        error = error.hypot(actual - expected);
        rounded = rounded.hypot((expected * units).trunc() / units);
    }
    assert!(rounded > 0.0 && rounded <= f64::from(RADIUS) / units);
    println!(
        "Local L2: input={norm:.8} clipped={clipped:.8} rounded={rounded:.8} noisy_error={error:.8}"
    );
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
#[test]
fn public_trial_rechecks_revocation_without_downloading_model_weights() {
    let fixture = Fixture::new();
    let (mut store, segment) = fixture.transcribed();
    let verified = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let example = store.next_job().unwrap().unwrap();
    assert_eq!(example.segment(), &verified);
    let adapter = crate::store::public_trial::synthetic_adapter();
    let bytes = crate::store::public_trial::trained_here(&store, &adapter);
    store.publish_candidate(&example, &bytes).unwrap();
    check_local_noise(&fixture, &store, &example, &bytes, false);
}

fn two_retries(fixture: &Fixture) -> (Store, Segment, Segment) {
    let (mut store, first) = fixture.transcribed();
    let second_info = store.import(&fixture.source).unwrap();
    let second = store
        .transcribe(
            &second_info.id,
            &mut FakeTranscriber::new().with_texts(vec!["두번째".into()]),
            &LanguageChoice::Auto,
            "test",
            "fixture-v1",
        )
        .unwrap()
        .remove(0);
    let accept = |s| {
        request(
            s,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        )
    };
    let saved = mutate_after_playback(&mut store, &accept(&first)).unwrap();
    mutate_after_playback(&mut store, &accept(&second)).unwrap();
    for _ in 0..2 {
        let job = store.next_job().unwrap().unwrap();
        store.retry_job(&job, "일시 오류").unwrap();
    }
    (store, saved, second)
}

#[test]
fn a_failing_first_retry_leaves_the_next_attempt_to_the_other_example() {
    use crate::training::{Foreground, run_candidate};
    use std::sync::Mutex;
    let fixture = Fixture::new();
    let (store, first, second) = two_retries(&fixture);
    let store = Mutex::new(store);
    let foreground = Foreground::default();
    assert!(
        run_candidate(&store, &foreground, |example, _, _| {
            assert_eq!(example.segment().id, first.id);
            Err("학습 실패".into())
        })
        .is_err()
    );
    assert!(
        run_candidate(&store, &foreground, |example, _, _| {
            assert_eq!(example.segment().id, second.id);
            Ok(Some(vec![9]))
        })
        .unwrap()
    );
    assert_eq!(
        store.lock().unwrap().next_job().unwrap().unwrap().segment(),
        &first
    );
}

#[test]
fn unsupported_pair_does_not_starve_another_retry_or_poison_a_new_revision() {
    use crate::training::{Foreground, run_candidate};
    use std::sync::Mutex;
    let fixture = Fixture::new();
    let (store, saved, second) = two_retries(&fixture);
    let store = Mutex::new(store);
    let foreground = Foreground::default();
    assert!(
        run_candidate(&store, &foreground, |example, _, _| {
            assert_eq!(example.segment().id, saved.id);
            Ok(None)
        })
        .unwrap()
    );
    assert!(
        run_candidate(&store, &foreground, |example, _, _| {
            assert_eq!(example.segment().id, second.id);
            Ok(Some(vec![1]))
        })
        .unwrap()
    );
    drop(store);
    let mut store = fixture.store();
    assert!(store.next_job().unwrap().is_none());
    assert_eq!(store.library(false).unwrap().retry_training, 1);
    let edited = mutate_after_playback(
        &mut store,
        &request(
            &saved,
            Action::SaveDraft {
                text: "짧은 수정본".into(),
            },
        ),
    )
    .unwrap();
    let corrected =
        mutate_after_playback(&mut store, &request(&edited, Action::ConfirmCorrection)).unwrap();
    assert_eq!(store.next_job().unwrap().unwrap().segment(), &corrected);
}

#[test]
fn reopening_removes_only_detached_speech_updates_and_rejects_corruption() {
    let fixture = Fixture::new();
    let (mut store, segment) = fixture.transcribed();
    let saved = mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let example = store.next_job().unwrap().unwrap();
    store.publish_candidate(&example, &[1, 2, 3]).unwrap();
    drop(store);
    let directory = fixture.root.join("app/speech-adapters");
    let path = fs::read_dir(&directory)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let other = directory.join("user-data");
    fs::write(&other, b"unrelated").unwrap();
    fs::write(&path, [5, 6, 7]).unwrap();
    let mut store = fixture.store();
    assert!(store.candidate(&example).is_err());
    mutate_after_playback(&mut store, &request(&saved, Action::Invalidate)).unwrap();
    drop(store);
    drop(fixture.store());
    assert!(!path.exists());
    assert_eq!(fs::read(&other).unwrap(), b"unrelated");
}

#[test]
fn renewal_requires_the_current_owner_and_revision() {
    let fixture = Fixture::new();
    let (mut first, segment) = fixture.transcribed();
    let saved = mutate_after_playback(
        &mut first,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let example = first.next_job().unwrap().unwrap();
    let mut second = fixture.store();
    assert!(!second.renew_job(&example).unwrap());
    assert!(first.renew_job(&example).unwrap());
    mutate_after_playback(&mut second, &request(&saved, Action::Invalidate)).unwrap();
    assert!(!first.renew_job(&example).unwrap());
    assert!(first.publish_candidate(&example, &[1]).is_err());
}

#[test]
fn training_reads_exactly_the_confirmed_samples_in_the_recording_language_and_checks_the_entire_source()
 {
    use crate::training::{Foreground, run_candidate};
    use std::sync::Mutex;
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let info = store.import(&fixture.source).unwrap();
    let segment = store
        .commit_transcription(
            &info,
            vec![seamone_core::TranscriptSegment {
                start_ms: 250,
                end_ms: 500,
                text: "확인".into(),
                timing: None,
                speaker: None,
            }],
            "test",
            "fixture-v1",
            Language::parse("ja").ok(),
        )
        .unwrap()
        .remove(0);
    mutate_after_playback(
        &mut store,
        &request(
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        ),
    )
    .unwrap();
    let store = Mutex::new(store);
    let foreground = Foreground::default();
    assert!(
        run_candidate(&store, &foreground, |example, audio, _| {
            assert_eq!(example.language().code(), "ja");
            assert_eq!(audio.len(), 4000);
            let expected: Vec<_> = (4000_i16..8000).map(|v| f32::from(v) / 32_768.0).collect();
            assert_eq!(audio, expected);
            Ok(Some(vec![1]))
        })
        .unwrap()
    );
}
