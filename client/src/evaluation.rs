//! Decides on the device whether its own change may join a round.
//! The base and the base with this one change are measured on confirmed examples
//! that the change was not trained on. The server only learns who takes part.

use crate::{
    LocalUpdate,
    contribution::{Failure, quantize},
};
use seamone_fl_contract::coefficient;
pub use seamone_fl_contract::evaluation::{
    Evaluator, Judgement, Measurement, Metric, Outcome, Unavailable,
};

#[cfg(test)]
mod tests;

/// Why this device sits the round out. The base adapter stays in use.
#[derive(Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// The change cannot be bounded and rounded to the shared integer scale.
    Update(Failure),
    /// The installed adapter has a different number of coefficients.
    Shape,
    /// No confirmed example is independent of the training sources.
    Withheld,
    /// The change made a group worse, or the comparison could not be made.
    Quality(Box<Judgement>),
}

/// A local change that did not worsen the base on this device's withheld examples.
/// Only this type can receive noise and enter a round.
#[derive(Debug)]
pub struct EvaluatedUpdate<'a> {
    pub(crate) update: LocalUpdate<'a>,
    judgement: Judgement,
}

impl EvaluatedUpdate<'_> {
    #[must_use]
    pub const fn judgement(&self) -> &Judgement {
        &self.judgement
    }
}

impl<'a> LocalUpdate<'a> {
    /// Compare the installed adapter with the same adapter plus the bounded,
    /// rounded change that this device would send before noise. Both lists name
    /// source recordings, and the evaluator measures the withheld ones only.
    /// # Errors
    /// Excludes changes that worsen any group, cannot be measured, share a source
    /// with the withheld examples or do not fit the installed adapter.
    pub fn evaluate(
        self,
        installed: &[f32],
        trained_on: &[[u8; 32]],
        withheld: &[[u8; 32]],
        evaluator: &mut impl Evaluator,
    ) -> Result<EvaluatedUpdate<'a>, Exclusion> {
        if installed.len() != self.values.len() {
            return Err(Exclusion::Shape);
        }
        if trained_on.is_empty()
            || withheld.is_empty()
            || withheld.iter().any(|id| trained_on.contains(id))
        {
            return Err(Exclusion::Withheld);
        }
        let candidate: Vec<_> = quantize(self.values)
            .map_err(Exclusion::Update)?
            .into_iter()
            .zip(installed)
            .map(|(steps, current)| current + coefficient(steps))
            .collect();
        let judgement = Judgement::compare(self.installed, installed, &candidate, evaluator);
        if *judgement.outcome() == Outcome::Passed {
            Ok(EvaluatedUpdate {
                update: self,
                judgement,
            })
        } else {
            Err(Exclusion::Quality(Box::new(judgement)))
        }
    }
}
