//! Versions of one adapter on the server. The mean of a secure sum becomes a
//! separate candidate, and only a candidate that did not worsen any group of the
//! server's own test set can replace the installed version. No device's own
//! change is known here, and no audio or text is stored.

use crate::{secure_sum::SecureSum, storage::Directory};
use seamone_fl_contract::{
    ModelKey, RoundKey, coefficient,
    evaluation::{Evaluator, Judgement, Outcome},
};
use std::{io, num::NonZeroU32, path::Path};

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// The round starts from another version, or an earlier round is already installed.
    Scope,
    /// The sum has a different number of coefficients.
    Shape,
    /// Another candidate is stored for this round.
    Conflict,
    /// The candidate made a group worse or could not be measured. The installed
    /// version stays.
    Rejected(Box<Judgement>),
    /// This candidate already failed an evaluation and cannot be tried again.
    Regressed,
    /// A later evaluation of this candidate started, so this one approves nothing.
    /// Only the evaluation that started last can.
    Withdrawn,
    /// Another evaluation of this candidate is still measuring and may find a
    /// regression. The approval stays valid and can be applied when that one ends.
    Evaluating,
    /// Installing failed and the previous version was installed again.
    NotInstalled,
    /// An installation stopped halfway. `recover` must finish before the next one.
    Interrupted,
    Storage(io::ErrorKind),
}

impl From<io::Error> for Refusal {
    fn from(error: io::Error) -> Self {
        Self::Storage(error.kind())
    }
}

/// A version could not be put in place completely.
#[derive(Debug, PartialEq, Eq)]
pub struct InstallFailed;

/// Puts one version where the model loads it from.
pub trait Installer {
    /// Replace whatever is in place, including a partly installed version.
    /// # Errors
    /// Returns `InstallFailed` when the version is not completely in place.
    fn install(&mut self, version: u64, adapter: &[f32]) -> Result<(), InstallFailed>;
}

/// The adapter that devices train from and candidates are compared with.
#[derive(Debug, PartialEq)]
pub struct Installed {
    pub key: ModelKey,
    pub coefficients: Vec<f32>,
}

/// The installed adapter plus the mean change of one round, not yet evaluated.
#[derive(Debug)]
pub struct Candidate {
    key: RoundKey,
    coefficients: Vec<f32>,
}

impl Candidate {
    #[must_use]
    pub fn coefficients(&self) -> &[f32] {
        &self.coefficients
    }
}

/// A candidate that passed the server's evaluation.
///
/// ```
/// use seamone_server::release::{Approved, Installer, Releases};
///
/// fn install(releases: &Releases, passed: Approved, installer: &mut impl Installer) {
///     let _ = releases.apply(&passed, installer);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use seamone_server::release::{Candidate, Installer, Releases};
///
/// fn install(releases: &Releases, unjudged: Candidate, installer: &mut impl Installer) {
///     let _ = releases.apply(&unjudged, installer);
/// }
/// ```
#[derive(Debug)]
pub struct Approved {
    candidate: Candidate,
    judgement: Judgement,
    evaluation: u64,
}

impl Approved {
    #[must_use]
    pub const fn judgement(&self) -> &Judgement {
        &self.judgement
    }
}

/// All versions of one adapter. Use one directory per learning task.
///
/// Only the sum of a finished secure round can become a candidate.
///
/// ```
/// use seamone_server::{release::Releases, secure_sum::SecureSum};
///
/// fn propose(releases: &Releases, sum: &SecureSum) {
///     let _ = releases.propose(sum);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use seamone_server::release::Releases;
///
/// fn propose(releases: &Releases, sum: &Vec<i32>) {
///     let _ = releases.propose(sum);
/// }
/// ```
pub struct Releases {
    directory: Directory,
    original: ModelKey,
    size: usize,
}

impl Releases {
    /// Open the versions of an adapter whose original has no effect on the base.
    /// # Errors
    /// Refuses a directory of another base or layout and storage failures.
    pub fn open(
        root: &Path,
        base: [u8; 32],
        adapter_layout: [u8; 32],
        coefficients: NonZeroU32,
    ) -> Result<Self, Refusal> {
        let releases = Self {
            directory: Directory::open(root)?,
            original: ModelKey {
                base,
                adapter_layout,
                adapter_version: 0,
            },
            size: usize::try_from(coefficients.get()).map_err(|_| Refusal::Shape)?,
        };
        let scope = [
            &base[..],
            &adapter_layout,
            &coefficients.get().to_le_bytes(),
        ]
        .concat();
        let directory = &releases.directory;
        let _guard = directory.lock()?;
        if directory.contains("scope")? {
            if directory.read("scope", scope.len())? != scope {
                return Err(Refusal::Scope);
            }
        } else if directory.contains_any(&[".candidate", ".judgement", "installed"])? {
            return Err(Refusal::Storage(io::ErrorKind::InvalidData));
        } else {
            directory.publish("scope", &scope, || Ok::<_, Refusal>(()))?;
        }
        Ok(releases)
    }

    /// The version new rounds start from. An interrupted installation does not
    /// change it.
    /// # Errors
    /// Returns storage failures and damaged versions.
    pub fn installed(&self) -> Result<Installed, Refusal> {
        let _guard = self.directory.lock()?;
        self.current()
    }

    /// Add the mean of a round's securely summed changes to the version the round
    /// started from and keep the result as a separate candidate.
    /// # Errors
    /// Refuses rounds of another version or size, a different candidate for the
    /// same round and storage failures.
    pub fn propose(&self, sum: &SecureSum) -> Result<Candidate, Refusal> {
        let offer = sum.offer();
        let participants = u16::try_from(offer.participants.get()).map_err(|_| Refusal::Shape)?;
        if sum.values().len() != self.size {
            return Err(Refusal::Shape);
        }
        let _guard = self.directory.lock()?;
        let installed = self.current()?;
        if offer.key.model != installed.key
            || !follows(offer.key.round, installed.key.adapter_version)
        {
            return Err(Refusal::Scope);
        }
        let coefficients = installed
            .coefficients
            .iter()
            .zip(sum.values())
            .map(|(current, &sum)| current + coefficient(sum) / f32::from(participants))
            .collect();
        let candidate = Candidate {
            key: offer.key,
            coefficients,
        };
        let name = candidate_name(offer.key.round);
        if !self.directory.contains(&name)? {
            let bytes = encode(&candidate);
            self.directory
                .publish(&name, &bytes, || Ok::<_, Refusal>(()))?;
        }
        self.check_stored(&candidate)?;
        Ok(candidate)
    }

    /// Compare a candidate with the version it was built from and keep the record.
    /// An earlier approval ends when the evaluation starts, so that it cannot
    /// outlive one that fails or stops. Evaluations may overlap, but only the one that
    /// started last can approve. One that could not finish may be repeated. A
    /// regression is final, even when it is found by an evaluation that started earlier.
    /// The candidate is held until the result is recorded, so that `apply` cannot
    /// install it in between.
    /// # Errors
    /// Refuses candidates that made any group worse, could not be measured, or no
    /// longer build on the installed version, evaluations that a later one replaced,
    /// and storage failures.
    pub fn judge(
        &self,
        candidate: Candidate,
        evaluator: &mut impl Evaluator,
    ) -> Result<Approved, Refusal> {
        let round = candidate.key.round;
        let (installed, evaluation, measuring) = {
            let _guard = self.directory.lock()?;
            (
                self.check_open(&candidate)?,
                self.start_evaluation(round)?,
                self.directory.hold(&candidate_name(round))?,
            )
        };
        let judgement = Judgement::compare(
            installed.key,
            &installed.coefficients,
            &candidate.coefficients,
            evaluator,
        );
        let _guard = self.directory.lock()?;
        drop(measuring);
        self.check_open(&candidate)?;
        let kind = match judgement.outcome() {
            Outcome::Passed => PASSED,
            Outcome::Regressed { .. } => REGRESSED,
            Outcome::Unmeasured => UNMEASURED,
        };
        if kind != REGRESSED && !self.is_latest(round, evaluation)? {
            return Err(Refusal::Withdrawn);
        }
        self.directory.publish(
            &judgement_name(round, kind),
            judgement.to_string().as_bytes(),
            || Ok::<_, Refusal>(()),
        )?;
        if *judgement.outcome() == Outcome::Passed {
            self.directory.remove(&judgement_name(round, UNMEASURED))?;
            Ok(Approved {
                candidate,
                judgement,
                evaluation,
            })
        } else {
            Err(Refusal::Rejected(Box::new(judgement)))
        }
    }

    /// Install an approved candidate as the next version. When installing it or
    /// recording it fails, put the previous version back before returning.
    /// # Errors
    /// Refuses candidates that no longer build on the installed version or whose
    /// last evaluation did not pass, unfinished installations, and storage failures.
    /// `Evaluating` means that an evaluation of this candidate has not ended yet.
    /// `Interrupted` means that the previous version could not be put back either.
    pub fn apply(
        &self,
        approved: &Approved,
        installer: &mut impl Installer,
    ) -> Result<ModelKey, Refusal> {
        let _guard = self.directory.lock()?;
        if self.directory.contains("installing")? {
            return Err(Refusal::Interrupted);
        }
        let Candidate { key, coefficients } = &approved.candidate;
        let previous = self.check_approved(approved)?;
        if self.directory.is_held(&candidate_name(key.round))? {
            return Err(Refusal::Evaluating);
        }
        self.directory
            .publish("installing", &key.round.to_le_bytes(), || {
                Ok::<_, Refusal>(())
            })?;
        let placed = installer
            .install(key.round, coefficients)
            .map_err(|InstallFailed| Refusal::NotInstalled)
            .and_then(|()| self.record(key.round))
            .and_then(|()| Ok(self.directory.remove("installing")?));
        if let Err(reason) = placed {
            self.restore(&previous, installer)
                .map_err(|_| Refusal::Interrupted)?;
            return Err(reason);
        }
        Ok(self.version(key.round))
    }

    /// Finish an installation that stopped halfway by installing the recorded
    /// version again. Call this once after every start.
    /// # Errors
    /// Returns `Interrupted` when the recorded version cannot be installed either,
    /// and storage failures.
    pub fn recover(&self, installer: &mut impl Installer) -> Result<ModelKey, Refusal> {
        let _guard = self.directory.lock()?;
        let recorded = self.current()?;
        if self.directory.contains("installing")? {
            self.restore(&recorded, installer)?;
        }
        Ok(recorded.key)
    }

    /// Put a version back in place and in the record. A failed write can leave
    /// either version recorded, so the record is compared before it is replaced.
    /// It is put back even when installing fails, so that `recover` continues here.
    fn restore(&self, previous: &Installed, installer: &mut impl Installer) -> Result<(), Refusal> {
        let version = previous.key.adapter_version;
        let placed = installer.install(version, &previous.coefficients);
        if self.current()?.key != previous.key {
            self.record(version)?;
        }
        placed.map_err(|InstallFailed| Refusal::Interrupted)?;
        Ok(self.directory.remove("installing")?)
    }

    /// Name the version that new rounds start from.
    fn record(&self, version: u64) -> Result<(), Refusal> {
        if version == self.original.adapter_version {
            return Ok(self.directory.remove("installed")?);
        }
        let version = version.to_le_bytes();
        self.directory
            .publish("installed", &version, || Ok::<_, Refusal>(()))
    }

    /// Number an evaluation before it measures anything. Evaluations that started
    /// earlier, also in another process, then no longer approve this candidate.
    fn start_evaluation(&self, round: u64) -> Result<u64, Refusal> {
        let name = evaluation_name(round);
        let previous = if self.directory.contains(&name)? {
            self.number(&name)?
        } else {
            0
        };
        let evaluation = previous.checked_add(1).ok_or(DAMAGED)?;
        self.directory
            .publish(&name, &evaluation.to_le_bytes(), || Ok::<_, Refusal>(()))?;
        self.directory.remove(&judgement_name(round, PASSED))?;
        Ok(evaluation)
    }

    fn is_latest(&self, round: u64, evaluation: u64) -> Result<bool, Refusal> {
        let name = evaluation_name(round);
        Ok(self.directory.holds(&name, &evaluation.to_le_bytes())?)
    }

    fn number(&self, name: &str) -> Result<u64, Refusal> {
        let bytes = self.directory.read(name, 8)?;
        let bytes = bytes.first_chunk().ok_or(DAMAGED)?;
        Ok(u64::from_le_bytes(*bytes))
    }

    /// The candidate still builds on the installed version and never regressed.
    fn check_open(&self, candidate: &Candidate) -> Result<Installed, Refusal> {
        let installed = self.current()?;
        if candidate.key.model != installed.key {
            return Err(Refusal::Scope);
        }
        self.check_stored(candidate)?;
        if self
            .directory
            .contains(&judgement_name(candidate.key.round, REGRESSED))?
        {
            return Err(Refusal::Regressed);
        }
        Ok(installed)
    }

    /// The approval comes from the evaluation of this candidate that started last.
    fn check_approved(&self, approved: &Approved) -> Result<Installed, Refusal> {
        let installed = self.check_open(&approved.candidate)?;
        let round = approved.candidate.key.round;
        let latest = self.is_latest(round, approved.evaluation)?;
        let record = approved.judgement.to_string();
        let passed = self
            .directory
            .holds(&judgement_name(round, PASSED), record.as_bytes())?;
        let unmeasured = self
            .directory
            .contains(&judgement_name(round, UNMEASURED))?;
        if latest && passed && !unmeasured {
            Ok(installed)
        } else {
            Err(Refusal::Withdrawn)
        }
    }

    fn check_stored(&self, candidate: &Candidate) -> Result<(), Refusal> {
        let stored = self
            .directory
            .read(&candidate_name(candidate.key.round), 8 + self.size * 4)?;
        if stored == encode(candidate) {
            Ok(())
        } else {
            Err(Refusal::Conflict)
        }
    }

    fn current(&self) -> Result<Installed, Refusal> {
        if !self.directory.contains("installed")? {
            return Ok(Installed {
                key: self.original,
                coefficients: vec![0.0; self.size],
            });
        }
        let version = self.number("installed")?;
        let stored = self
            .directory
            .read(&candidate_name(version), 8 + self.size * 4)?;
        let (predecessor, payload) = stored.split_first_chunk::<8>().ok_or(DAMAGED)?;
        if !follows(version, u64::from_le_bytes(*predecessor)) {
            return Err(DAMAGED);
        }
        let coefficients: Vec<_> = payload
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        if coefficients.iter().all(|value| value.is_finite()) {
            Ok(Installed {
                key: self.version(version),
                coefficients,
            })
        } else {
            Err(DAMAGED)
        }
    }

    const fn version(&self, adapter_version: u64) -> ModelKey {
        ModelKey {
            adapter_version,
            ..self.original
        }
    }
}

const DAMAGED: Refusal = Refusal::Storage(io::ErrorKind::InvalidData);
const PASSED: &str = "passed";
const REGRESSED: &str = "regressed";
const UNMEASURED: &str = "unmeasured";

const fn follows(version: u64, predecessor: u64) -> bool {
    version > predecessor
}

fn candidate_name(round: u64) -> String {
    format!("{round}.candidate")
}

/// Holds the number of the evaluation of this round's candidate that started last.
fn evaluation_name(round: u64) -> String {
    format!("{round}.evaluation")
}

fn judgement_name(round: u64, outcome: &str) -> String {
    format!("{round}-{outcome}.judgement")
}

/// The version a candidate was built from, then its coefficients.
fn encode(candidate: &Candidate) -> Vec<u8> {
    candidate
        .key
        .model
        .adapter_version
        .to_le_bytes()
        .into_iter()
        .chain(
            candidate
                .coefficients
                .iter()
                .flat_map(|value| value.to_le_bytes()),
        )
        .collect()
}
