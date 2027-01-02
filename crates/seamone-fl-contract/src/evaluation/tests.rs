use super::*;
use alloc::{string::ToString, vec};

const MODEL: ModelKey = ModelKey {
    base: [0xab; 32],
    adapter_layout: [0xcd; 32],
    adapter_version: 4,
};

struct Replies(Vec<Result<Vec<Measurement>, Unavailable>>);

impl Evaluator for Replies {
    fn set_version(&self) -> [u8; 32] {
        [0xef; 32]
    }

    fn measure(&mut self, _: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        self.0.remove(0)
    }
}

fn count(language: &str, metric: Metric, errors: u64, total: u64) -> Measurement {
    Measurement {
        language: language.into(),
        metric,
        errors,
        total,
    }
}

fn judge(base: Vec<Measurement>, candidate: Vec<Measurement>) -> Judgement {
    Judgement::compare(
        MODEL,
        &[0.0],
        &[1.0],
        &mut Replies(vec![Ok(base), Ok(candidate)]),
    )
}

#[test]
fn a_gain_in_one_language_does_not_hide_a_loss_in_another() {
    let judgement = judge(
        vec![
            count("ko", Metric::Word, 9, 20),
            count("en", Metric::Word, 1, 20),
        ],
        vec![
            count("ko", Metric::Word, 0, 20),
            count("en", Metric::Word, 2, 20),
        ],
    );
    assert_eq!(
        *judgement.outcome(),
        Outcome::Regressed {
            language: "en".into(),
            metric: Metric::Word
        }
    );
}

#[test]
fn a_missing_name_is_a_regression_even_when_fewer_characters_are_wrong() {
    let judgement = judge(
        vec![
            count("ko", Metric::Character, 9, 90),
            count("ko", Metric::Name, 0, 3),
        ],
        vec![
            count("ko", Metric::Name, 1, 3),
            count("ko", Metric::Character, 2, 90),
        ],
    );
    assert_eq!(
        *judgement.outcome(),
        Outcome::Regressed {
            language: "ko".into(),
            metric: Metric::Name
        }
    );
}

#[test]
fn equal_or_fewer_errors_in_every_group_pass() {
    for errors in [0, 3] {
        let judgement = judge(
            vec![count("ko", Metric::Number, 3, 5)],
            vec![count("ko", Metric::Number, errors, 5)],
        );
        assert_eq!(*judgement.outcome(), Outcome::Passed);
    }
}

#[test]
fn a_failed_or_incomparable_evaluation_never_passes() {
    let valid = || vec![count("ko", Metric::Word, 3, 5)];
    for replies in [
        vec![Err(Unavailable)],
        vec![Ok(valid()), Err(Unavailable)],
        vec![Ok(vec![])],
        vec![Ok(valid()), Ok(vec![])],
        vec![Ok(valid()), Ok(vec![count("ko", Metric::Word, 0, 4)])],
        vec![Ok(valid()), Ok(vec![count("ko", Metric::Name, 0, 5)])],
        vec![Ok(valid()), Ok(vec![count("en", Metric::Word, 0, 5)])],
        vec![
            Ok([valid(), valid()].concat()),
            Ok([valid(), valid()].concat()),
        ],
        vec![
            Ok(vec![count("ko", Metric::Word, 0, 0)]),
            Ok(vec![count("ko", Metric::Word, 0, 0)]),
        ],
        vec![
            Ok(vec![count("네 안녕하세요", Metric::Word, 1, 2)]),
            Ok(vec![count("네 안녕하세요", Metric::Word, 1, 2)]),
        ],
    ] {
        let judgement = Judgement::compare(MODEL, &[0.0], &[1.0], &mut Replies(replies));
        assert_eq!(*judgement.outcome(), Outcome::Unmeasured);
        assert!(judgement.to_string().starts_with("outcome unmeasured\n"));
        assert!(!judgement.to_string().contains("안녕"));
    }
}

#[test]
fn a_record_names_the_versions_the_counts_and_the_reason() {
    let judgement = judge(
        vec![count("ko", Metric::Word, 3, 5)],
        vec![count("ko", Metric::Word, 4, 5)],
    );
    let expected = [
        "outcome regressed ko word".into(),
        ["base ", &"ab".repeat(32)].concat(),
        ["layout ", &"cd".repeat(32)].concat(),
        "adapter_version 4".into(),
        ["set ", &"ef".repeat(32)].concat(),
        "ko word 3 -> 4 of 5".into(),
        String::new(),
    ]
    .join("\n");
    assert_eq!(judgement.to_string(), expected);
}

struct ChangingSet {
    calls: u8,
    changes_after: u8,
}

impl Evaluator for ChangingSet {
    fn set_version(&self) -> [u8; 32] {
        [if self.calls >= self.changes_after {
            2
        } else {
            1
        }; 32]
    }

    fn measure(&mut self, _: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        self.calls += 1;
        Ok(vec![count("ko", Metric::Word, 1, 5)])
    }
}

fn assert_changed_set_is_unmeasured(changes_after: u8) {
    let mut evaluator = ChangingSet {
        calls: 0,
        changes_after,
    };
    let judgement = Judgement::compare(MODEL, &[0.0], &[1.0], &mut evaluator);
    assert_eq!(*judgement.outcome(), Outcome::Unmeasured);
    assert_eq!(judgement.set_version(), [1; 32]);
    assert!(!judgement.to_string().contains("ko word"));
    assert_eq!(evaluator.calls, changes_after);
}

#[test]
fn a_set_change_during_base_measurement_invalidates_the_comparison() {
    assert_changed_set_is_unmeasured(1);
}

#[test]
fn a_set_change_during_candidate_measurement_invalidates_the_comparison() {
    assert_changed_set_is_unmeasured(2);
}

#[test]
fn a_stable_reported_set_keeps_the_same_measurements() {
    let mut evaluator = ChangingSet {
        calls: 0,
        changes_after: 3,
    };
    let judgement = Judgement::compare(MODEL, &[0.0], &[1.0], &mut evaluator);
    assert_eq!(*judgement.outcome(), Outcome::Passed);
    assert_eq!(judgement.set_version(), [1; 32]);
    assert!(judgement.to_string().contains("ko word 1 -> 1 of 5"));
    assert_eq!(evaluator.calls, 2);
}
