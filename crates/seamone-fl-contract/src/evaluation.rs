//! Compares a base adapter with a candidate on the same withheld examples.
//! A judgement keeps error counts and versions, never audio or text.

use crate::ModelKey;
use alloc::{string::String, vec::Vec};
use core::fmt;

#[cfg(test)]
mod tests;

/// What an evaluator counts. Names and numbers count omissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Metric {
    Character,
    Word,
    Name,
    Number,
}

/// Errors of one adapter for one language and metric.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measurement {
    /// Lowercase language code such as `ko`.
    pub language: String,
    pub metric: Metric,
    pub errors: u64,
    pub total: u64,
}

impl Measurement {
    fn group(&self) -> (&str, Metric) {
        (&self.language, self.metric)
    }

    fn is_valid(&self) -> bool {
        self.total > 0
            && matches!(self.language.len(), 2 | 3)
            && self.language.bytes().all(|byte| byte.is_ascii_lowercase())
    }
}

/// The evaluator could not measure an adapter.
#[derive(Debug, PartialEq, Eq)]
pub struct Unavailable;

/// Scores one adapter at a time on a fixed set, with one scorer for every call.
pub trait Evaluator {
    /// Identifies the examples and the scorer, so that results stay comparable.
    fn set_version(&self) -> [u8; 32];

    /// Count the errors of the base model with this adapter applied.
    /// # Errors
    /// Returns `Unavailable` when any example cannot be measured.
    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    /// The first group in which the candidate makes more errors than the base.
    Regressed {
        language: String,
        metric: Metric,
    },
    /// The evaluator failed, or both adapters were not measured on the same examples.
    Unmeasured,
}

/// One comparison and the evidence behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgement {
    model: ModelKey,
    set: [u8; 32],
    base: Vec<Measurement>,
    candidate: Vec<Measurement>,
    outcome: Outcome,
}

impl Judgement {
    /// Measure both adapters with the same evaluator and reported set version.
    /// No group may get worse. A changed set version makes the comparison unmeasured.
    #[must_use]
    pub fn compare(
        model: ModelKey,
        base: &[f32],
        candidate: &[f32],
        evaluator: &mut impl Evaluator,
    ) -> Self {
        let set = evaluator.set_version();
        let mut measured = |adapter| {
            let mut counts = evaluator.measure(adapter).unwrap_or_default();
            if evaluator.set_version() != set {
                return Vec::new();
            }
            counts.sort_by(|a, b| a.group().cmp(&b.group()));
            counts
        };
        let base = measured(base);
        let candidate = if base.is_empty() {
            Vec::new()
        } else {
            measured(candidate)
        };
        let outcome = outcome(&base, &candidate);
        Self {
            model,
            set,
            base,
            candidate,
            outcome,
        }
    }

    #[must_use]
    pub const fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    #[must_use]
    pub const fn model(&self) -> ModelKey {
        self.model
    }

    #[must_use]
    pub const fn set_version(&self) -> [u8; 32] {
        self.set
    }
}

fn outcome(base: &[Measurement], candidate: &[Measurement]) -> Outcome {
    let comparable = !base.is_empty()
        && base.len() == candidate.len()
        && base
            .windows(2)
            .all(|pair| pair[0].group() < pair[1].group())
        && base.iter().zip(candidate).all(|(before, after)| {
            before.is_valid() && before.group() == after.group() && before.total == after.total
        });
    if !comparable {
        return Outcome::Unmeasured;
    }
    base.iter()
        .zip(candidate)
        .find(|(before, after)| after.errors > before.errors)
        .map_or(Outcome::Passed, |(group, _)| Outcome::Regressed {
            language: group.language.clone(),
            metric: group.metric,
        })
}

impl fmt::Display for Metric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Character => "character",
            Self::Word => "word",
            Self::Name => "name",
            Self::Number => "number",
        })
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Passed => f.write_str("passed"),
            Self::Regressed { language, metric } => write!(f, "regressed {language} {metric}"),
            Self::Unmeasured => f.write_str("unmeasured"),
        }
    }
}

struct Hex<'a>(&'a [u8]);

impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// The record each stage keeps. Counts appear only when they can be compared.
impl fmt::Display for Judgement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "outcome {}", self.outcome)?;
        writeln!(f, "base {}", Hex(&self.model.base))?;
        writeln!(f, "layout {}", Hex(&self.model.adapter_layout))?;
        writeln!(f, "adapter_version {}", self.model.adapter_version)?;
        writeln!(f, "set {}", Hex(&self.set))?;
        if self.outcome == Outcome::Unmeasured {
            return Ok(());
        }
        for (before, after) in self.base.iter().zip(&self.candidate) {
            writeln!(
                f,
                "{} {} {} -> {} of {}",
                before.language, before.metric, before.errors, after.errors, before.total
            )?;
        }
        Ok(())
    }
}
