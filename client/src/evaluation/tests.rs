use super::*;
use crate::{ModelKey, contribution::UNITS};

const MODEL: ModelKey = ModelKey {
    base: [1; 32],
    adapter_layout: [2; 32],
    adapter_version: 5,
};
const TRAINED: [[u8; 32]; 1] = [[7; 32]];
const WITHHELD: [[u8; 32]; 2] = [[8; 32], [9; 32]];

/// Each example is answered correctly while its own coefficient stays positive.
struct Signs {
    seen: Vec<Vec<f32>>,
    available: usize,
}

impl Evaluator for Signs {
    fn set_version(&self) -> [u8; 32] {
        [6; 32]
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        self.seen.push(adapter.to_vec());
        if self.seen.len() > self.available {
            return Err(Unavailable);
        }
        Ok(vec![Measurement {
            language: "ko".into(),
            metric: Metric::Word,
            errors: adapter.iter().filter(|&&value| value <= 0.0).count() as u64,
            total: adapter.len() as u64,
        }])
    }
}

fn signs() -> Signs {
    Signs {
        seen: vec![],
        available: 2,
    }
}

fn evaluate<'a>(
    values: &'a [f32],
    installed: &[f32],
    trained_on: &[[u8; 32]],
    withheld: &[[u8; 32]],
    evaluator: &mut Signs,
) -> Result<EvaluatedUpdate<'a>, Exclusion> {
    LocalUpdate::check(MODEL, values.len(), values)
        .unwrap()
        .evaluate(installed, trained_on, withheld, evaluator)
}

#[test]
fn the_candidate_is_the_installed_adapter_plus_the_change_that_would_be_sent() {
    let mut signs = signs();
    let values = [3.0, -4.0];
    let passed = evaluate(&values, &[0.5, 0.25], &TRAINED, &WITHHELD, &mut signs).unwrap();
    assert_eq!(*passed.judgement().outcome(), Outcome::Passed);
    assert_eq!(passed.judgement().model(), MODEL);
    assert_eq!(passed.judgement().set_version(), [6; 32]);
    let steps = quantize(&values).unwrap();
    assert_eq!(steps, [39_321, -52_428]);
    let sent = |index: usize, start: f64| start + f64::from(steps[index]) / f64::from(UNITS);
    assert_eq!(signs.seen[0], [0.5, 0.25]);
    for (seen, expected) in signs.seen[1].iter().zip([sent(0, 0.5), sent(1, 0.25)]) {
        assert!((f64::from(*seen) - expected).abs() < 1e-7);
    }
}

#[test]
fn a_change_that_breaks_a_withheld_example_is_excluded_with_its_record() {
    let result = evaluate(
        &[0.0, -1.0],
        &[0.01, 0.01],
        &TRAINED,
        &WITHHELD,
        &mut signs(),
    );
    let Err(Exclusion::Quality(judgement)) = result else {
        panic!("a worse candidate was admitted")
    };
    assert_eq!(
        *judgement.outcome(),
        Outcome::Regressed {
            language: "ko".into(),
            metric: Metric::Word
        }
    );
    assert!(judgement.to_string().contains("ko word 0 -> 1 of 2"));
}

#[test]
fn a_failed_evaluation_of_either_adapter_excludes_the_change() {
    for available in [0, 1] {
        let mut signs = Signs {
            available,
            ..signs()
        };
        let result = evaluate(&[1.0], &[0.0], &TRAINED, &WITHHELD, &mut signs);
        let Err(Exclusion::Quality(judgement)) = result else {
            panic!("an unmeasured candidate was admitted")
        };
        assert_eq!(*judgement.outcome(), Outcome::Unmeasured);
    }
}

#[test]
fn examples_from_a_training_source_or_no_examples_cannot_admit_a_change() {
    for (trained_on, sources) in [
        (&TRAINED[..], &[][..]),
        (&[], &WITHHELD),
        (&TRAINED, &[WITHHELD[0], TRAINED[0]]),
    ] {
        let mut signs = signs();
        let result = evaluate(&[1.0], &[0.0], trained_on, sources, &mut signs);
        assert_eq!(result.err(), Some(Exclusion::Withheld));
        assert_eq!(signs.seen, Vec::<Vec<f32>>::new());
    }
}

#[test]
fn a_change_too_small_to_send_or_of_another_shape_is_not_measured() {
    let mut signs = signs();
    let result = evaluate(
        &[f32::MIN_POSITIVE],
        &[0.0],
        &TRAINED,
        &WITHHELD,
        &mut signs,
    );
    assert_eq!(result.err(), Some(Exclusion::Update(Failure::Magnitude)));
    let result = evaluate(&[1.0], &[0.0, 0.0], &TRAINED, &WITHHELD, &mut signs);
    assert_eq!(result.err(), Some(Exclusion::Shape));
    assert_eq!(signs.seen, Vec::<Vec<f32>>::new());
}

struct ChangingSigns(Signs);

impl Evaluator for ChangingSigns {
    fn set_version(&self) -> [u8; 32] {
        [if self.0.seen.is_empty() { 6 } else { 7 }; 32]
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        self.0.measure(adapter)
    }
}

#[test]
fn a_device_cannot_join_when_the_evaluation_set_changes() {
    let values = [1.0];
    let local = LocalUpdate::check(MODEL, values.len(), &values).unwrap();
    let mut evaluator = ChangingSigns(signs());
    let result = local.evaluate(&[1.0], &TRAINED, &WITHHELD, &mut evaluator);
    let Err(Exclusion::Quality(judgement)) = result else {
        panic!("a different set approved the local change");
    };
    assert_eq!(*judgement.outcome(), Outcome::Unmeasured);
    assert_eq!(evaluator.0.seen.len(), 1);
}
