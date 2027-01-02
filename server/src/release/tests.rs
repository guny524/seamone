use super::*;
use crate::secure_sum::tests::collected;
use seamone_fl_contract::{
    Offer, UNITS,
    evaluation::{Measurement, Metric, Unavailable},
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

const BASE: [u8; 32] = [1; 32];
const LAYOUT: [u8; 32] = [2; 32];
const SIZE: NonZeroU32 = NonZeroU32::new(2).unwrap();

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.tmp/release-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn open(&self) -> Releases {
        Releases::open(&self.0, BASE, LAYOUT, SIZE).unwrap()
    }

    fn record(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn offer(version: u64, round: u64) -> Offer {
    Offer {
        key: RoundKey {
            model: ModelKey {
                base: BASE,
                adapter_layout: LAYOUT,
                adapter_version: version,
            },
            round,
        },
        coefficients: SIZE,
        participants: 3.try_into().unwrap(),
        expires_at_unix_seconds: u64::MAX,
    }
}

/// A sum that three enrolled devices sent under masks and opened together.
fn sum(offer: Offer, total: &[i32]) -> SecureSum {
    let fixture = Fixture::new();
    let parts = [total.to_vec(), vec![0; total.len()], vec![0; total.len()]];
    collected(&fixture.0, offer, &parts).unwrap()
}

/// One independent example per coefficient, answered while it is not negative.
struct Answers {
    available: usize,
}

impl Evaluator for Answers {
    fn set_version(&self) -> [u8; 32] {
        [7; 32]
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        self.available = self.available.checked_sub(1).ok_or(Unavailable)?;
        Ok(vec![Measurement {
            language: "ko".into(),
            metric: Metric::Word,
            errors: adapter.iter().filter(|&&value| value < 0.0).count() as u64,
            total: adapter.len() as u64,
        }])
    }
}

const fn answers() -> Answers {
    Answers { available: 2 }
}

/// Loads a version in two steps and can stop between them.
#[derive(Default)]
struct Device {
    version: Option<u64>,
    loaded: Vec<f32>,
    failures: Vec<u64>,
    stop: bool,
}

impl Installer for Device {
    fn install(&mut self, version: u64, adapter: &[f32]) -> Result<(), InstallFailed> {
        self.version = None;
        self.loaded = adapter[..1].to_vec();
        assert!(!self.stop, "the process stopped while installing");
        if self.failures.contains(&version) {
            return Err(InstallFailed);
        }
        self.loaded = adapter.to_vec();
        self.version = Some(version);
        Ok(())
    }
}

fn approve(releases: &Releases, version: u64, round: u64, total: &[i32]) -> Approved {
    let candidate = releases
        .propose(&sum(offer(version, round), total))
        .unwrap();
    releases.judge(candidate, &mut answers()).unwrap()
}

fn assert_close(actual: &[f32], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert!((f64::from(*actual) - expected).abs() < 1e-7);
    }
}

#[test]
fn a_passing_candidate_becomes_the_version_the_next_round_starts_from() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let mut device = Device::default();
    assert_eq!(releases.installed().unwrap().coefficients, [0.0, 0.0]);

    let approved = approve(&releases, 0, 8, &[3 * 1024, 6 * 1024]);
    assert_eq!(*approved.judgement().outcome(), Outcome::Passed);
    assert_eq!(releases.installed().unwrap().key.adapter_version, 0);
    let version = releases.apply(&approved, &mut device).unwrap();
    assert_eq!(version, offer(8, 9).key.model);
    assert_eq!(device.version, Some(8));
    let expected = [1024.0 / f64::from(UNITS), 2048.0 / f64::from(UNITS)];
    assert_close(&device.loaded, &expected);
    drop(releases);

    let reopened = fixture.open();
    let installed = reopened.installed().unwrap();
    assert_eq!(installed.key, version);
    assert_eq!(installed.coefficients, device.loaded);
    let next = reopened
        .propose(&sum(offer(8, 9), &[-3 * 1024, 0]))
        .unwrap();
    assert_close(next.coefficients(), &[0.0, expected[1]]);
    assert_eq!(
        reopened.propose(&sum(offer(0, 10), &[0, 0])).err(),
        Some(Refusal::Scope)
    );
    assert_eq!(
        reopened.propose(&sum(offer(8, 8), &[0, 0])).err(),
        Some(Refusal::Scope)
    );
}

#[test]
fn a_regressed_candidate_is_kept_apart_and_cannot_be_tried_again() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let worse = sum(offer(0, 8), &[9_000, -3]);
    let candidate = releases.propose(&worse).unwrap();
    let Err(Refusal::Rejected(judgement)) = releases.judge(candidate, &mut answers()) else {
        panic!("a worse candidate was approved")
    };
    assert_eq!(
        *judgement.outcome(),
        Outcome::Regressed {
            language: "ko".into(),
            metric: Metric::Word
        }
    );
    assert_eq!(releases.installed().unwrap().key.adapter_version, 0);
    assert_eq!(
        fixture.record("8-regressed.judgement"),
        judgement.to_string()
    );
    assert!(fixture.0.join("8.candidate").exists());
    let again = fixture.open().propose(&worse).unwrap();
    assert_eq!(
        releases.judge(again, &mut answers()).err(),
        Some(Refusal::Regressed)
    );
}

#[test]
fn a_failed_evaluation_keeps_the_installed_version_and_may_be_repeated() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    for available in [0, 1] {
        let candidate = releases.propose(&sum(offer(0, 8), &[3, 3])).unwrap();
        let Err(Refusal::Rejected(judgement)) =
            releases.judge(candidate, &mut Answers { available })
        else {
            panic!("an unmeasured candidate was approved")
        };
        assert_eq!(*judgement.outcome(), Outcome::Unmeasured);
        assert_eq!(releases.installed().unwrap().key.adapter_version, 0);
    }
    let approved = approve(&releases, 0, 8, &[3, 3]);
    releases.apply(&approved, &mut Device::default()).unwrap();
    assert_eq!(releases.installed().unwrap().key.adapter_version, 8);
}

#[test]
fn an_approval_ends_when_a_later_evaluation_does_not_finish() {
    for available in [0, 1] {
        let fixture = Fixture::new();
        let releases = fixture.open();
        let approved = approve(&releases, 0, 8, &[3, 3]);
        let again = releases.propose(&sum(offer(0, 8), &[3, 3])).unwrap();
        assert!(matches!(
            releases.judge(again, &mut Answers { available }),
            Err(Refusal::Rejected(_))
        ));
        let mut device = Device::default();
        for releases in [releases, fixture.open()] {
            assert_eq!(
                releases.apply(&approved, &mut device).err(),
                Some(Refusal::Withdrawn)
            );
        }
        assert_eq!(device.version, None);
        let releases = fixture.open();
        assert_eq!(releases.installed().unwrap().key.adapter_version, 0);
        let approved = approve(&releases, 0, 8, &[3, 3]);
        releases.apply(&approved, &mut device).unwrap();
        assert_eq!(device.version, Some(8));
    }
}

/// Tries to install an earlier approval while the candidate is measured again.
struct Impatient<'a> {
    releases: &'a Releases,
    approved: &'a Approved,
    device: &'a mut Device,
    answers: Answers,
}

impl Evaluator for Impatient<'_> {
    fn set_version(&self) -> [u8; 32] {
        self.answers.set_version()
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        assert_eq!(
            self.releases.apply(self.approved, self.device).err(),
            Some(Refusal::Withdrawn)
        );
        self.answers.measure(adapter)
    }
}

#[test]
fn an_approval_ends_as_soon_as_a_later_evaluation_starts() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let approved = approve(&releases, 0, 8, &[3, 3]);
    let again = releases.propose(&sum(offer(0, 8), &[3, 3])).unwrap();
    let mut device = Device::default();
    let mut impatient = Impatient {
        releases: &releases,
        approved: &approved,
        device: &mut device,
        answers: answers(),
    };
    let repeated = releases.judge(again, &mut impatient).unwrap();
    assert_eq!(device.version, None);
    releases.apply(&repeated, &mut device).unwrap();
    assert_eq!(device.version, Some(8));
}

/// Runs a later evaluation completely while an earlier one is still measuring.
struct Overtaken<F> {
    later: Option<F>,
    result: Answers,
    regresses: bool,
}

impl<F: FnOnce()> Evaluator for Overtaken<F> {
    fn set_version(&self) -> [u8; 32] {
        self.result.set_version()
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        if let Some(later) = self.later.take() {
            later();
        }
        let mut counts = self.result.measure(adapter)?;
        if self.regresses && adapter.iter().any(|&value| value != 0.0) {
            counts[0].errors += 1;
        }
        Ok(counts)
    }
}

#[test]
fn a_pass_that_arrives_after_a_later_evaluation_failed_approves_nothing() {
    for available in [0, 1] {
        let fixture = Fixture::new();
        let releases = fixture.open();
        let total = sum(offer(0, 8), &[3, 3]);
        let later = || {
            let other = fixture.open();
            let candidate = other.propose(&total).unwrap();
            assert!(matches!(
                other.judge(candidate, &mut Answers { available }),
                Err(Refusal::Rejected(_))
            ));
        };
        let mut overtaken = Overtaken {
            later: Some(later),
            result: answers(),
            regresses: false,
        };
        let earlier = releases.propose(&total).unwrap();
        assert_eq!(
            releases.judge(earlier, &mut overtaken).err(),
            Some(Refusal::Withdrawn)
        );
        let failed = fixture.record("8-unmeasured.judgement");
        assert!(failed.starts_with("outcome unmeasured"), "{failed}");
        assert!(!fixture.0.join("8-passed.judgement").exists());

        let approved = approve(&fixture.open(), 0, 8, &[3, 3]);
        let mut device = Device::default();
        releases.apply(&approved, &mut device).unwrap();
        assert_eq!(device.version, Some(8));
    }
}

#[test]
fn only_the_evaluation_that_started_last_approves_or_withdraws() {
    for available in [0, 1, 2] {
        let fixture = Fixture::new();
        let releases = fixture.open();
        let total = sum(offer(0, 8), &[3, 3]);
        let mut newest = None;
        let mut overtaken = Overtaken {
            later: Some(|| newest = Some(approve(&fixture.open(), 0, 8, &[3, 3]))),
            result: Answers { available },
            regresses: false,
        };
        let earlier = releases.propose(&total).unwrap();
        assert_eq!(
            releases.judge(earlier, &mut overtaken).err(),
            Some(Refusal::Withdrawn)
        );
        assert!(!fixture.0.join("8-unmeasured.judgement").exists());
        let mut device = Device::default();
        releases.apply(&newest.unwrap(), &mut device).unwrap();
        assert_eq!(device.version, Some(8));
    }
}

#[test]
fn a_regression_blocks_the_candidate_even_when_a_later_evaluation_passed() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let total = sum(offer(0, 8), &[3, 3]);
    let mut newest = None;
    let mut overtaken = Overtaken {
        later: Some(|| newest = Some(approve(&fixture.open(), 0, 8, &[3, 3]))),
        result: answers(),
        regresses: true,
    };
    let earlier = releases.propose(&total).unwrap();
    assert!(matches!(
        releases.judge(earlier, &mut overtaken),
        Err(Refusal::Rejected(_))
    ));
    let mut device = Device::default();
    assert_eq!(
        releases.apply(&newest.unwrap(), &mut device).err(),
        Some(Refusal::Regressed)
    );
    assert_eq!(device.version, None);
}

/// Runs an earlier evaluation of round 8 while a later one passes and tries to
/// install. Returns the earlier result, the later approval and what is installed.
fn install_during_an_earlier_evaluation(
    fixture: &Fixture,
    regresses: bool,
) -> (Result<Approved, Refusal>, Approved, Device) {
    let releases = fixture.open();
    let total = sum(offer(0, 8), &[3, 3]);
    let mut device = Device::default();
    let mut newest = None;
    let mut overtaken = Overtaken {
        later: Some(|| {
            let other = fixture.open();
            let approved = approve(&other, 0, 8, &[3, 3]);
            assert_eq!(
                other.apply(&approved, &mut device).err(),
                Some(Refusal::Evaluating)
            );
            assert_eq!(other.installed().unwrap().key.adapter_version, 0);
            newest = Some(approved);
        }),
        result: answers(),
        regresses,
    };
    let earlier = releases.judge(releases.propose(&total).unwrap(), &mut overtaken);
    assert_eq!(device.version, None);
    (earlier, newest.unwrap(), device)
}

#[test]
fn a_regression_is_recorded_before_a_later_approval_can_be_installed() {
    let fixture = Fixture::new();
    let (earlier, newest, mut device) = install_during_an_earlier_evaluation(&fixture, true);
    let Err(Refusal::Rejected(judgement)) = earlier else {
        panic!("the regression was not reported: {earlier:?}")
    };
    assert!(matches!(judgement.outcome(), Outcome::Regressed { .. }));
    assert_eq!(
        fixture.record("8-regressed.judgement"),
        judgement.to_string()
    );
    let releases = fixture.open();
    assert_eq!(
        releases.apply(&newest, &mut device).err(),
        Some(Refusal::Regressed)
    );
    assert_eq!(device.version, None);
    assert_eq!(releases.installed().unwrap().key.adapter_version, 0);
}

#[test]
fn a_later_approval_is_installed_once_the_earlier_evaluation_ends_without_a_regression() {
    let fixture = Fixture::new();
    let (earlier, newest, mut device) = install_during_an_earlier_evaluation(&fixture, false);
    assert_eq!(earlier.err(), Some(Refusal::Withdrawn));
    fixture.open().apply(&newest, &mut device).unwrap();
    assert_eq!(device.version, Some(8));
}

#[test]
fn an_evaluation_that_stopped_does_not_hold_back_the_next_approval() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let candidate = releases.propose(&sum(offer(0, 8), &[3, 3])).unwrap();
    thread::scope(|scope| {
        let run = scope.spawn(|| {
            let mut stopped = Overtaken {
                later: Some(|| panic!("the process stopped while measuring")),
                result: answers(),
                regresses: false,
            };
            releases.judge(candidate, &mut stopped)
        });
        assert!(run.join().is_err());
    });
    let approved = approve(&fixture.open(), 0, 8, &[3, 3]);
    let mut device = Device::default();
    releases.apply(&approved, &mut device).unwrap();
    assert_eq!(device.version, Some(8));
}

#[test]
fn an_evaluation_of_another_round_does_not_hold_back_an_approval() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let approved = approve(&releases, 0, 8, &[3, 3]);
    let mut device = Device::default();
    let mut overtaken = Overtaken {
        later: Some(|| {
            fixture.open().apply(&approved, &mut device).unwrap();
        }),
        result: answers(),
        regresses: true,
    };
    let other = releases.propose(&sum(offer(0, 9), &[6, 6])).unwrap();
    assert_eq!(
        releases.judge(other, &mut overtaken).err(),
        Some(Refusal::Scope)
    );
    assert_eq!(device.version, Some(8));
}

#[test]
fn an_old_approval_does_not_return_when_a_later_evaluation_passes() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let old = approve(&releases, 0, 8, &[3, 3]);
    let new = approve(&fixture.open(), 0, 8, &[3, 3]);
    assert_eq!(old.judgement(), new.judgement());
    let mut device = Device::default();
    assert_eq!(
        releases.apply(&old, &mut device).err(),
        Some(Refusal::Withdrawn)
    );
    assert_eq!(device.version, None);
    releases.apply(&new, &mut device).unwrap();
    assert_eq!(device.version, Some(8));
}

/// Makes one file of the record unwritable while a version is being placed, and
/// may make it writable again when the previous version is put back.
struct Blocked<'a> {
    device: &'a mut Device,
    file: PathBuf,
    version: u64,
    clears: bool,
}

impl Installer for Blocked<'_> {
    fn install(&mut self, version: u64, adapter: &[f32]) -> Result<(), InstallFailed> {
        if version == self.version {
            if self.file.exists() {
                fs::remove_file(&self.file).unwrap();
            }
            fs::create_dir(&self.file).unwrap();
        } else if self.clears {
            fs::remove_dir(&self.file).unwrap();
        }
        self.device.install(version, adapter)
    }
}

#[test]
fn a_version_that_cannot_be_recorded_is_replaced_by_the_previous_one_at_once() {
    for previous in [0, 8] {
        for (blocked, clears) in [
            ("pending", true),
            ("pending", false),
            ("installing", true),
            ("installing", false),
        ] {
            let fixture = Fixture::new();
            let releases = fixture.open();
            let mut device = Device::default();
            if previous == 8 {
                let first = approve(&releases, 0, 8, &[3_000, 3_000]);
                releases.apply(&first, &mut device).unwrap();
            }
            let before = releases.installed().unwrap();
            let next = approve(&releases, previous, 9, &[30, 30]);
            let file = fixture.0.join(blocked);
            let refusal = releases.apply(
                &next,
                &mut Blocked {
                    device: &mut device,
                    file: file.clone(),
                    version: 9,
                    clears,
                },
            );
            assert_eq!(device.version, Some(previous));
            assert_eq!(device.loaded, before.coefficients);
            assert_eq!(releases.installed().unwrap(), before);
            if blocked == "installing" && !clears {
                assert_eq!(refusal, Err(Refusal::Interrupted));
                assert_eq!(
                    releases.apply(&next, &mut device).err(),
                    Some(Refusal::Interrupted)
                );
            } else {
                assert!(matches!(refusal, Err(Refusal::Storage(_))));
                assert!(!fixture.0.join("installing").exists());
            }

            if !clears {
                fs::remove_dir(&file).unwrap();
            }
            assert_eq!(releases.recover(&mut device).unwrap(), before.key);
            releases.apply(&next, &mut device).unwrap();
            assert_eq!(device.version, Some(9));
        }
    }
}

#[test]
fn a_failed_installation_puts_the_previous_version_back() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let mut device = Device::default();
    let first = approve(&releases, 0, 8, &[3_000, 3_000]);
    releases.apply(&first, &mut device).unwrap();
    let previous = device.loaded.clone();

    device.failures = vec![9];
    let second = approve(&releases, 8, 9, &[30, 30]);
    assert_eq!(
        releases.apply(&second, &mut device).err(),
        Some(Refusal::NotInstalled)
    );
    assert_eq!(device.version, Some(8));
    assert_eq!(device.loaded, previous);
    assert_eq!(releases.installed().unwrap().key.adapter_version, 8);

    device.failures.clear();
    releases.apply(&second, &mut device).unwrap();
    assert_eq!(device.version, Some(9));
}

#[test]
fn an_installation_that_stopped_halfway_is_undone_after_a_restart() {
    for process_stopped in [false, true] {
        let fixture = Fixture::new();
        let releases = fixture.open();
        let mut device = Device::default();
        let first = approve(&releases, 0, 8, &[3_000, 3_000]);
        releases.apply(&first, &mut device).unwrap();
        let previous = device.loaded.clone();
        let second = approve(&releases, 8, 9, &[30, 30]);
        if process_stopped {
            device.stop = true;
            thread::scope(|scope| {
                let run = scope.spawn(|| releases.apply(&second, &mut device));
                assert!(run.join().is_err());
            });
            device.stop = false;
        } else {
            device.failures = vec![8, 9];
            assert_eq!(
                releases.apply(&second, &mut device).err(),
                Some(Refusal::Interrupted)
            );
        }
        assert_eq!(device.version, None);
        drop(releases);

        let restarted = fixture.open();
        assert_eq!(restarted.installed().unwrap().key.adapter_version, 8);
        let waiting = approve(&restarted, 8, 9, &[30, 30]);
        assert_eq!(
            restarted.apply(&waiting, &mut device).err(),
            Some(Refusal::Interrupted)
        );
        device.failures.clear();
        let version = restarted.recover(&mut device).unwrap();
        assert_eq!(version.adapter_version, 8);
        assert_eq!((device.version, &device.loaded), (Some(8), &previous));
        let retried = approve(&restarted, 8, 9, &[30, 30]);
        restarted.apply(&retried, &mut device).unwrap();
        assert_eq!(device.version, Some(9));
    }
}

#[test]
fn an_approval_expires_when_another_round_is_installed_first() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let slower = approve(&releases, 0, 8, &[3, 3]);
    let faster = approve(&releases, 0, 9, &[6, 6]);
    let mut device = Device::default();
    releases.apply(&faster, &mut device).unwrap();
    assert_eq!(
        releases.apply(&slower, &mut device).err(),
        Some(Refusal::Scope)
    );
    assert_eq!(device.version, Some(9));
}

#[test]
fn a_regression_found_after_an_approval_still_blocks_the_installation() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let approved = approve(&releases, 0, 8, &[3, 3]);
    fs::write(fixture.0.join("8-regressed.judgement"), "").unwrap();
    let mut device = Device::default();
    assert_eq!(
        releases.apply(&approved, &mut device).err(),
        Some(Refusal::Regressed)
    );
    assert_eq!(device.version, None);
}

#[test]
fn a_round_has_one_candidate_of_the_adapter_size() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    for total in [&[0][..], &[0, 0, 0]] {
        let other = Offer {
            coefficients: u32::try_from(total.len()).unwrap().try_into().unwrap(),
            ..offer(0, 8)
        };
        assert_eq!(
            releases.propose(&sum(other, total)).err(),
            Some(Refusal::Shape)
        );
    }
    let limit = offer(0, 8).sum_limit().unwrap();
    let largest = sum(offer(0, 8), &[limit, -limit]);
    releases.propose(&largest).unwrap();
    releases.propose(&largest).unwrap();
    assert_eq!(
        releases.propose(&sum(offer(0, 8), &[limit, limit])).err(),
        Some(Refusal::Conflict)
    );
}

#[test]
fn versions_of_another_adapter_or_without_a_scope_are_not_opened() {
    let fixture = Fixture::new();
    let total = sum(offer(0, 8), &[3, 3]);
    fixture.open().propose(&total).unwrap();
    for (base, layout, size) in [
        ([9; 32], LAYOUT, SIZE),
        (BASE, [9; 32], SIZE),
        (BASE, LAYOUT, 3.try_into().unwrap()),
    ] {
        let other = Releases::open(&fixture.0, base, layout, size);
        assert_eq!(other.err(), Some(Refusal::Scope));
    }
    fs::remove_file(fixture.0.join("scope")).unwrap();
    assert_eq!(
        Releases::open(&fixture.0, BASE, LAYOUT, SIZE).err(),
        Some(Refusal::Storage(io::ErrorKind::InvalidData))
    );
}

/// Weight changes that rank-one factors make on a two-by-two output, by definition.
fn product(factor: [f64; 2], input: [f64; 2]) -> [f64; 4] {
    [
        factor[0] * input[0],
        factor[0] * input[1],
        factor[1] * input[0],
        factor[1] * input[1],
    ]
}

fn mean<const N: usize>(vectors: [[f64; N]; 3]) -> [f64; N] {
    std::array::from_fn(|index| vectors.iter().map(|vector| vector[index]).sum::<f64>() / 3.0)
}

fn candidate_of<const N: usize>(changes: [[i32; N]; 3]) -> Vec<f32> {
    let fixture = Fixture::new();
    let size = u32::try_from(N).unwrap().try_into().unwrap();
    let releases = Releases::open(&fixture.0, BASE, LAYOUT, size).unwrap();
    let round = Offer {
        coefficients: size,
        ..offer(0, 8)
    };
    let rounds = Fixture::new();
    let total = collected(&rounds.0, round, &changes.map(|change| change.to_vec())).unwrap();
    let candidate = releases.propose(&total).unwrap();
    candidate.coefficients().to_vec()
}

const STEPS: i32 = 1 << 12;

#[test]
fn with_one_fixed_factor_the_mean_coefficient_is_the_mean_weight_change() {
    let fixed = [0.5, -2.0];
    let factors = [[1, -1], [3, 5], [-2, 7]];
    let candidate = candidate_of(factors.map(|factor| factor.map(|value| value * STEPS)));
    let scale = f64::from(STEPS) / f64::from(UNITS);
    let reference =
        mean(factors.map(|factor| product(factor.map(|v| f64::from(v) * scale), fixed)));
    let weights = product([f64::from(candidate[0]), f64::from(candidate[1])], fixed);
    assert_close(
        &candidate,
        &mean(factors.map(|f| f.map(|v| f64::from(v) * scale))),
    );
    for (weight, reference) in weights.iter().zip(reference) {
        assert!((weight - reference).abs() < 1e-7);
    }
}

#[test]
fn two_trained_factors_must_be_multiplied_before_they_are_averaged() {
    let factors = [[1, 0], [-1, 0], [0, 1]];
    let inputs = [[1, 0], [-1, 0], [0, 1]];
    let products: [[i32; 4]; 3] = std::array::from_fn(|device| {
        let (factor, input) = (factors[device], inputs[device]);
        [
            factor[0] * input[0],
            factor[0] * input[1],
            factor[1] * input[0],
            factor[1] * input[1],
        ]
    });
    let reference = mean(products.map(|weights| weights.map(f64::from)));
    let separately = product(
        mean(factors.map(|factor| factor.map(f64::from))),
        mean(inputs.map(|input| input.map(f64::from))),
    );
    assert!((reference[0] - 2.0 / 3.0).abs() < 1e-12);
    assert!(separately[0].abs() < 1e-12);

    let candidate = candidate_of(products.map(|weights| weights.map(|value| value * STEPS)));
    let scale = f64::from(STEPS) / f64::from(UNITS);
    assert_close(&candidate, &reference.map(|weight| weight * scale));
}

struct ChangingAnswers(Answers);

impl Evaluator for ChangingAnswers {
    fn set_version(&self) -> [u8; 32] {
        [if self.0.available == 0 { 8 } else { 7 }; 32]
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        self.0.measure(adapter)
    }
}

#[test]
fn a_changed_evaluation_set_cannot_approve_a_release() {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let round = offer(0, 8);
    let summed = sum(round, &[3 * 1024, 6 * 1024]);
    let candidate = releases.propose(&summed).unwrap();
    let result = releases.judge(candidate, &mut ChangingAnswers(answers()));
    let Err(Refusal::Rejected(judgement)) = result else {
        panic!("a changed set approved a release");
    };
    assert_eq!(*judgement.outcome(), Outcome::Unmeasured);
    assert_eq!(releases.installed().unwrap().key.adapter_version, 0);

    let candidate = releases.propose(&summed).unwrap();
    let approved = releases.judge(candidate, &mut answers()).unwrap();
    assert_eq!(*approved.judgement().outcome(), Outcome::Passed);
    let mut device = Device::default();
    let version = releases.apply(&approved, &mut device).unwrap();
    assert_eq!(version.adapter_version, 8);
}

fn installed_fixture() -> Fixture {
    let fixture = Fixture::new();
    let releases = fixture.open();
    let mut device = Device::default();
    let first = approve(&releases, 0, 8, &[3_000, 3_000]);
    releases.apply(&first, &mut device).unwrap();
    let second = approve(&releases, 8, 10, &[30, 30]);
    releases.apply(&second, &mut device).unwrap();
    fixture
}

fn replace_predecessor(fixture: &Fixture, base: u64) {
    let path = fixture.0.join(candidate_name(10));
    let mut bytes = fs::read(&path).unwrap();
    bytes[..8].copy_from_slice(&base.to_le_bytes());
    fs::write(path, bytes).unwrap();
}

#[test]
fn installed_adapter_rejects_an_impossible_persisted_predecessor() {
    for base in [10, 11, u64::MAX] {
        let fixture = installed_fixture();
        replace_predecessor(&fixture, base);
        assert_eq!(fixture.open().installed().err(), Some(DAMAGED));
    }
}

#[test]
fn a_new_round_cannot_start_from_a_release_with_an_impossible_predecessor() {
    let fixture = installed_fixture();
    replace_predecessor(&fixture, 10);
    let reopened = fixture.open();
    assert_eq!(
        reopened.propose(&sum(offer(10, 12), &[30, 30])).err(),
        Some(DAMAGED)
    );
    assert!(!fixture.0.join(candidate_name(12)).exists());
}

#[test]
fn recovery_does_not_reinstall_a_release_with_an_impossible_predecessor() {
    let fixture = installed_fixture();
    let releases = fixture.open();
    let next = approve(&releases, 10, 12, &[30, 30]);
    let mut device = Device {
        failures: vec![10, 12],
        ..Device::default()
    };
    assert_eq!(
        releases.apply(&next, &mut device),
        Err(Refusal::Interrupted)
    );
    drop(releases);
    let marker = fixture.0.join("installing");
    let before = fs::read(&marker).unwrap();
    replace_predecessor(&fixture, 11);
    let mut recovering = Device::default();
    assert_eq!(fixture.open().recover(&mut recovering), Err(DAMAGED));
    assert_eq!(recovering.version, None);
    assert_eq!(recovering.loaded, Vec::<f32>::new());
    assert_eq!(fs::read(marker).unwrap(), before);
}

#[test]
fn a_valid_nonconsecutive_predecessor_survives_restart_and_allows_the_next_round() {
    let fixture = installed_fixture();
    let reopened = fixture.open();
    let installed = reopened.installed().unwrap();
    assert_eq!(installed.key.adapter_version, 10);
    let expected = 1_010.0 / f64::from(UNITS);
    assert_close(&installed.coefficients, &[expected, expected]);
    let next = approve(&reopened, 10, 12, &[30, 30]);
    let mut device = Device::default();
    assert_eq!(
        reopened.apply(&next, &mut device).unwrap().adapter_version,
        12
    );
    assert_eq!(device.version, Some(12));
}
