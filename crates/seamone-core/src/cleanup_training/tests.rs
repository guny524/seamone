use self::Language::{English, Japanese, Korean};
use super::*;
use crate::{
    dictation::joined_text,
    review::{Action, MAX_TEXT_BYTES, Request as Review, SampleRange, Segment, Verdict},
    speech,
};

#[derive(Debug, PartialEq, Eq)]
enum Language {
    Korean,
    Japanese,
    English,
}

impl RecordingLanguage for Language {
    fn separates_words(&self) -> bool {
        *self != Japanese
    }
}

fn korean() -> speech::Language {
    speech::Language::parse("ko").unwrap()
}

fn verified(recording: &str, id: &str, start: u64, text: &str) -> EligibleExample {
    let line = Segment {
        id: id.into(),
        recording_id: recording.into(),
        recording_revision: 1,
        revision: 1,
        range: SampleRange {
            start,
            end: start + 1600,
        },
        machine_text: text.into(),
        machine_timing: None,
        text: text.into(),
        verdict: None,
        needs_correction: false,
        error_marked_text: None,
        verified: None,
        speaker: None,
    };
    let review = Review {
        event_id: "event".into(),
        segment_id: id.into(),
        expected_revision: 1,
        action: Action::Judge {
            verdict: Verdict::Yes,
        },
    };
    EligibleExample::check(
        &line.apply(&review, 3200).unwrap(),
        3200,
        true,
        Some(&korean()),
    )
    .unwrap()
}

struct Fixture {
    recording: RecordingInfo,
    lines: [EligibleExample; 2],
}

impl Fixture {
    fn new(id: &str) -> Self {
        Self {
            recording: RecordingInfo {
                id: id.into(),
                name: "meeting".into(),
                samples: 3200,
                revision: 1,
                engine: "test".into(),
                model: "test".into(),
                language: Some(korean()),
            },
            lines: [
                verified(id, "a", 0, " 회의를 "),
                verified(id, "b", 1600, "시작합니다"),
            ],
        }
    }

    fn request(&self) -> Request<'_> {
        Request {
            recording_id: &self.recording.id,
            edit_revision: 3,
        }
    }

    fn snapshot(&self) -> Snapshot<'_, Language> {
        Snapshot {
            recording: &self.recording,
            language: &Korean,
            segment_count: 2,
            verified: &self.lines,
            edit: Edit {
                key: self.request(),
                recording_revision: 1,
                confirmed: true,
                sources: &[("a", 2), ("b", 2)],
                original: "회의를 시작합니다",
                edited: "회의를 시작합니다.",
            },
        }
    }
}

fn rejected(key: Request<'_>, row: Snapshot<'_, Language>, reason: Rejection) {
    let mut row = Some(row);
    let result = with_batch(
        &Korean,
        &[key],
        |_| row.take(),
        |_| panic!("must not train"),
    );
    assert_eq!(result, Err(reason));
}

#[test]
fn only_one_call_after_all_requests_pass() {
    let first = Fixture::new("one");
    let last = Fixture::new("two");
    let keys = [first.request(), last.request()];
    let mut rows = [first.snapshot(), last.snapshot()];
    rows[1].edit.edited = "회의를 시작합니다!";
    let mut rows = rows.into_iter();
    let trained = with_batch(
        &Korean,
        &keys,
        |_| rows.next(),
        |batch| {
            assert_eq!(batch.language(), &Korean);
            assert_eq!(
                batch.pairs(),
                &[
                    ("회의를 시작합니다", "회의를 시작합니다."),
                    ("회의를 시작합니다", "회의를 시작합니다!")
                ]
            );
            2
        },
    );
    assert_eq!(trained, Ok(2));
}

#[test]
fn a_bad_last_row_discards_valid_predecessors() {
    let first = Fixture::new("one");
    let last = Fixture::new("two");
    for reason in [
        Rejection::Language,
        Rejection::Unconfirmed,
        Rejection::Stale,
    ] {
        let mut bad = last.snapshot();
        match reason {
            Rejection::Language => bad.language = &English,
            Rejection::Unconfirmed => bad.edit.confirmed = false,
            _ => bad.edit.key.edit_revision += 1,
        }
        let mut rows = [first.snapshot(), bad].into_iter();
        assert_eq!(
            with_batch(
                &Korean,
                &[first.request(), last.request()],
                |_| rows.next(),
                |_| panic!("partial batch")
            ),
            Err(reason)
        );
    }
}

#[test]
fn reconfirming_the_same_text_does_not_revive_a_queued_edit() {
    let row = Fixture::new("one");
    let key = row.request();
    assert!(with_batch(&Korean, &[key], |_| Some(row.snapshot()), |_| ()).is_ok());
    let mut fresh = row.snapshot();
    fresh.edit.sources = &[("a", 1), ("b", 2)];
    rejected(key, fresh, Rejection::Stale);
    let mut fresh = row.snapshot();
    fresh.edit.recording_revision += 1;
    rejected(key, fresh, Rejection::Stale);
    let mut fresh = row.snapshot();
    fresh.edit.key.edit_revision += 1;
    rejected(key, fresh, Rejection::Stale);
    rejected(
        Fixture::new("other").request(),
        row.snapshot(),
        Rejection::Stale,
    );
}

#[test]
fn partial_reordered_repeated_and_foreign_lines_are_rejected() {
    let row = Fixture::new("one");
    let mut partial = row.snapshot();
    partial.edit.sources = &[("a", 2)];
    partial.verified = &row.lines[..1];
    partial.edit.original = "회의를";
    rejected(row.request(), partial, Rejection::Stale);
    let mut reordered = row.snapshot();
    reordered.edit.sources = &[("b", 2), ("a", 2)];
    rejected(row.request(), reordered, Rejection::Stale);
    let duplicate = [row.lines[0].clone(), row.lines[0].clone()];
    let mut repeated = row.snapshot();
    repeated.edit.sources = &[("a", 2), ("a", 2)];
    repeated.verified = &duplicate;
    repeated.edit.original = "회의를 회의를";
    rejected(row.request(), repeated, Rejection::Stale);
    let other = Fixture::new("other");
    let mut foreign = row.snapshot();
    foreign.verified = &other.lines;
    rejected(row.request(), foreign, Rejection::Stale);
}

#[test]
fn missing_duplicate_and_empty_requests_cannot_train() {
    let fixture = Fixture::new("one");
    let key = fixture.request();
    let train = |_: &Batch<'_, Language>| -> () { panic!("invalid input") };
    assert_eq!(
        with_batch(&Korean, &[], |_| None, train),
        Err(Rejection::Empty)
    );
    assert_eq!(
        with_batch(&Korean, &[key], |_| None, train),
        Err(Rejection::Stale)
    );
    assert_eq!(
        with_batch(&Korean, &[key, key], |_| Some(fixture.snapshot()), train),
        Err(Rejection::DuplicateRecording)
    );
}

#[test]
fn check_every_byte_of_the_original_and_validate_the_edit() {
    let fixture = Fixture::new("one");
    for text in [
        "",
        "회의를",
        "회의를 시작합니다.",
        "회의를시작합니다",
        "회의를  시작합니다",
    ] {
        let mut row = fixture.snapshot();
        row.edit.original = text;
        rejected(fixture.request(), row, Rejection::Stale);
    }
    for text in ["  ", &"a".repeat(MAX_TEXT_BYTES + 1)] {
        let mut row = fixture.snapshot();
        row.edit.edited = text;
        rejected(fixture.request(), row, Rejection::InvalidText);
    }
}

#[test]
fn recording_budget_counts_stored_text_before_trimming_or_inserting_spaces() {
    let fixture = Fixture::new("one");
    let text = "a".repeat(MAX_TEXT_BYTES);
    let count = MAX_RECORDING_TEXT_BYTES / MAX_TEXT_BYTES;
    let mut lines: Vec<_> = (0..count)
        .map(|index| verified("one", &index.to_string(), 0, &text))
        .collect();
    lines.push(verified("one", "extra", 0, " b "));
    let sources: Vec<_> = lines
        .iter()
        .map(|line| (line.segment().id.as_str(), 2))
        .collect();
    let whole = vec![text.as_str(); count].join(" ");
    let mut row = fixture.snapshot();
    row.segment_count = count;
    row.verified = &lines[..count];
    row.edit.sources = &sources[..count];
    row.edit.original = &whole;
    row.edit.edited = &text;
    let mut row = Some(row);
    assert_eq!(
        with_batch(
            &Korean,
            &[fixture.request()],
            |_| row.take(),
            |batch| batch.pairs()[0].0.len()
        ),
        Ok(whole.len())
    );
    let mut over = fixture.snapshot();
    over.segment_count = lines.len();
    over.verified = &lines;
    over.edit.sources = &sources;
    let longer = format!("{whole} b");
    over.edit.original = &longer;
    rejected(fixture.request(), over, Rejection::InvalidText);
}

#[test]
fn a_corrected_transcript_supersedes_the_machine_text() {
    let mut fixture = Fixture::new("one");
    let mut line = fixture.lines[1].segment().clone();
    for action in [
        Action::Invalidate,
        Action::Judge {
            verdict: Verdict::No,
        },
        Action::CorrectAndConfirm {
            text: "마칩니다".into(),
        },
    ] {
        let request = Review {
            event_id: line.revision.to_string(),
            segment_id: line.id.clone(),
            expected_revision: line.revision,
            action,
        };
        line = line.apply(&request, 3200).unwrap();
    }
    fixture.lines[1] = EligibleExample::check(&line, 3200, true, Some(&korean())).unwrap();
    let sources = [("a", 2), ("b", line.revision)];
    let mut stale = fixture.snapshot();
    stale.edit.sources = &sources;
    rejected(fixture.request(), stale, Rejection::Stale);
    let mut fresh = fixture.snapshot();
    fresh.edit.sources = &sources;
    fresh.edit.original = "회의를 마칩니다";
    fresh.edit.edited = "회의를 마칩니다.";
    let mut fresh = Some(fresh);
    assert_eq!(
        with_batch(
            &Korean,
            &[fixture.request()],
            |_| fresh.take(),
            |batch| batch.pairs()[0] == ("회의를 마칩니다", "회의를 마칩니다.")
        ),
        Ok(true)
    );
}

#[test]
fn matching_reversed_sources_and_labels_cannot_override_audio_order() {
    let mut fixture = Fixture::new("one");
    fixture.lines.reverse();
    let mut row = fixture.snapshot();
    row.edit.original = "시작합니다 회의를";
    row.edit.sources = &[("b", 2), ("a", 2)];
    rejected(fixture.request(), row, Rejection::Stale);
}

#[test]
fn simultaneous_and_overlapping_speech_in_recorded_order_remains_eligible() {
    let mut fixture = Fixture::new("one");
    for start in [0, 800] {
        fixture.lines[1] = verified("one", "b", start, "시작합니다");
        assert!(
            with_batch(
                &Korean,
                &[fixture.request()],
                |_| Some(fixture.snapshot()),
                |_| ()
            )
            .is_ok()
        );
    }
}

#[test]
fn japanese_segments_join_without_an_inserted_space() {
    let mut fixture = Fixture::new("one");
    fixture.lines = [
        verified("one", "a", 0, " 会議を"),
        verified("one", "b", 1600, "始めます "),
    ];
    let mut row = fixture.snapshot();
    row.language = &Japanese;
    row.edit.original = "会議を始めます";
    row.edit.edited = "会議を始めます。";
    let mut row = Some(row);
    assert_eq!(
        with_batch(
            &Japanese,
            &[fixture.request()],
            |_| row.take(),
            |batch| batch.pairs()[0].0 == "会議を始めます"
        ),
        Ok(true)
    );
}

#[test]
fn the_original_joined_for_any_recording_language_is_accepted_only_in_that_language() {
    let fixture = Fixture::new("one");
    let texts = || {
        fixture
            .lines
            .iter()
            .map(|line| line.segment().text.as_str())
    };
    for (code, other) in [("ko", "ja"), ("en", "th"), ("ja", "ko"), ("th", "en")] {
        let language = speech::Language::parse(code).unwrap();
        for (spacing, accepted) in [(code, Ok(())), (other, Err(Rejection::Stale))] {
            let spacing = speech::Language::parse(spacing).unwrap();
            let original = joined_text(texts(), Some(&spacing));
            let row = fixture.snapshot();
            let mut row = Some(Snapshot {
                recording: row.recording,
                language: &language,
                segment_count: row.segment_count,
                verified: row.verified,
                edit: Edit {
                    original: &original,
                    ..row.edit
                },
            });
            assert_eq!(
                with_batch(&language, &[fixture.request()], |_| row.take(), |_| ()),
                accepted,
                "{code}"
            );
        }
    }
}
