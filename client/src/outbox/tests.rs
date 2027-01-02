use super::*;
use crate::{
    LocalUpdate, Rejection, RoundKey,
    evaluation::{Evaluator, Measurement, Metric, Unavailable},
    fresh_bytes,
};
use std::{
    collections::BTreeSet,
    num::NonZeroU32,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

const MODEL: ModelKey = ModelKey {
    base: [1; 32],
    adapter_layout: [2; 32],
    adapter_version: 5,
};
const OFFER: Offer = Offer {
    key: RoundKey {
        model: MODEL,
        round: 8,
    },
    coefficients: NonZeroU32::new(2).unwrap(),
    participants: NonZeroU32::new(3).unwrap(),
    expires_at_unix_seconds: 100,
};
const SEAT: Seat = Seat {
    slot: 1,
    session: [3; 32],
};
const EVIDENCE: [u8; 32] = [4; 32];

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.tmp/outbox-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn begin(&self, now: u64) -> Result<Outbox, Refusal> {
        Outbox::begin(&self.0, MODEL, OFFER, SEAT, EVIDENCE, now)
    }

    fn files(&self) -> BTreeSet<String> {
        fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != "lock")
            .collect()
    }

    /// A device whose evaluated change received its noise.
    fn sampled() -> Self {
        let fixture = Self::new();
        let outbox = fixture.begin(1).unwrap();
        outbox
            .sample_once(evaluated(MODEL, &[1.0, 1.0]), 1, fresh_bytes)
            .unwrap();
        fixture
    }

    /// A device that also stored its first request.
    fn sent() -> Self {
        let fixture = Self::sampled();
        let outbox = fixture.begin(1).unwrap();
        outbox.seal(b"first request", 1).unwrap();
        fixture
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Unchanged;

impl Evaluator for Unchanged {
    fn set_version(&self) -> [u8; 32] {
        [6; 32]
    }

    fn measure(&mut self, _: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        Ok(vec![Measurement {
            language: "ko".into(),
            metric: Metric::Word,
            errors: 1,
            total: 2,
        }])
    }
}

fn evaluated(model: ModelKey, values: &[f32]) -> EvaluatedUpdate<'_> {
    LocalUpdate::check(model, values.len(), values)
        .unwrap()
        .evaluate(
            &vec![0.0; values.len()],
            &[[7; 32]],
            &[[8; 32]],
            &mut Unchanged,
        )
        .unwrap()
}

fn values(mut sample: NoisyUpdate) -> Vec<i32> {
    sample.local_input(OFFER, SEAT.slot, 1).unwrap().to_vec()
}

fn names<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
    names.into_iter().map(String::from).collect()
}

#[test]
fn a_restarted_device_gets_the_same_noise_and_the_same_request() {
    let fixture = Fixture::new();
    let first = fixture.begin(1).unwrap();
    assert!(first.sampled(1).unwrap().is_none());
    assert_eq!(first.sealed(1), Ok(None));
    let drawn = values(
        first
            .sample_once(evaluated(MODEL, &[1.0, 1.0]), 1, fresh_bytes)
            .unwrap(),
    );
    assert_eq!(first.seal(b"first request", 1).unwrap(), b"first request");
    drop(first);

    let restarted = fixture.begin(99).unwrap();
    assert_eq!(values(restarted.sampled(2).unwrap().unwrap()), drawn);
    let retrained = evaluated(MODEL, &[-1.0, 0.5]);
    assert_eq!(
        values(restarted.sample_once(retrained, 2, fresh_bytes).unwrap()),
        drawn
    );
    assert_eq!(restarted.sealed(2).unwrap().unwrap(), b"first request");
    assert_eq!(restarted.seal(b"other", 2).unwrap(), b"first request");
}

#[test]
fn simultaneous_restarts_draw_noise_once() {
    let fixture = Fixture::new();
    let drawn: Vec<_> = thread::scope(|scope| {
        let attempts: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let outbox = fixture.begin(1).unwrap();
                    let update = evaluated(MODEL, &[1.0, 1.0]);
                    values(outbox.sample_once(update, 1, fresh_bytes).unwrap())
                })
            })
            .collect();
        attempts
            .into_iter()
            .map(|run| run.join().unwrap())
            .collect()
    });
    assert!(drawn.iter().all(|sample| *sample == drawn[0]));
}

#[test]
fn a_changed_review_source_or_adapter_ends_the_round_and_erases_the_request() {
    let fixture = Fixture::sent();
    let outbox = fixture.begin(1).unwrap();
    let changed = Outbox::begin(&fixture.0, MODEL, OFFER, SEAT, [5; 32], 1);
    assert_eq!(changed.err(), Some(Refusal::Superseded));
    assert_eq!(fixture.files(), names(["active", "8.closed"]));
    assert_eq!(outbox.sealed(1), Err(Refusal::Closed));
    assert_eq!(fixture.begin(1).err(), Some(Refusal::Closed));
}

#[test]
fn expiry_is_remembered_when_the_clock_moves_back() {
    for restart in [false, true] {
        let fixture = Fixture::sent();
        if restart {
            assert_eq!(fixture.begin(100).err(), Some(Refusal::Expired));
        } else {
            let outbox = fixture.begin(99).unwrap();
            assert_eq!(outbox.sealed(100), Err(Refusal::Expired));
        }
        assert_eq!(fixture.files(), names(["active", "8.closed"]));
        assert_eq!(fixture.begin(99).err(), Some(Refusal::Closed));
    }
}

#[test]
fn leaving_a_round_erases_it_and_does_not_block_the_next_round() {
    let fixture = Fixture::sent();
    let old = fixture.begin(1).unwrap();
    Outbox::close(&fixture.0, OFFER, SEAT).unwrap();
    assert_eq!(fixture.files(), names(["active", "8.closed"]));
    assert_eq!(fixture.begin(1).err(), Some(Refusal::Closed));

    let mut next = OFFER;
    next.key.round = 9;
    Outbox::close(&fixture.0, next, SEAT).unwrap();
    let outbox = Outbox::begin(&fixture.0, MODEL, next, SEAT, EVIDENCE, 1).unwrap();
    assert_eq!(fixture.files(), names(["active"]));
    assert_eq!(outbox.sealed(1), Ok(None));
    assert_eq!(old.sealed(1), Err(Refusal::Scope));
    assert_eq!(fixture.begin(1).err(), Some(Refusal::Scope));
    assert_eq!(Outbox::close(&fixture.0, OFFER, SEAT), Err(Refusal::Scope));
}

#[test]
fn a_new_round_erases_an_unfinished_one() {
    let fixture = Fixture::sent();
    let mut next = OFFER;
    next.key.round = 9;
    let expired = Outbox::begin(&fixture.0, MODEL, next, SEAT, EVIDENCE, 100);
    assert_eq!(expired.err(), Some(Refusal::Expired));
    assert_eq!(
        fixture.files(),
        names([
            "active",
            "8.drawn",
            "8.sample",
            "8.seal_started",
            "8.sealed"
        ])
    );
    Outbox::begin(&fixture.0, MODEL, next, SEAT, EVIDENCE, 1).unwrap();
    assert_eq!(fixture.files(), names(["active"]));
}

#[test]
fn a_recorded_round_keeps_its_offer_roster_slot_and_installed_adapter() {
    let fixture = Fixture::sent();
    let before = fixture.files();
    let mut other_deadline = OFFER;
    other_deadline.expires_at_unix_seconds = 200;
    let mut other_version = OFFER;
    other_version.key.model.adapter_version = 6;
    let other_roster = Seat {
        session: [9; 32],
        ..SEAT
    };
    for (installed, offer, seat) in [
        (MODEL, other_deadline, SEAT),
        (MODEL, other_version, SEAT),
        (other_version.key.model, OFFER, SEAT),
        (other_version.key.model, other_version, SEAT),
        (MODEL, OFFER, Seat { slot: 2, ..SEAT }),
        (MODEL, OFFER, Seat { slot: 3, ..SEAT }),
        (MODEL, OFFER, other_roster),
    ] {
        let result = Outbox::begin(&fixture.0, installed, offer, seat, EVIDENCE, 1);
        assert_eq!(result.err(), Some(Refusal::Scope));
        assert_eq!(fixture.files(), before);
    }
    assert!(fixture.begin(1).unwrap().sealed(1).unwrap().is_some());
}

#[test]
fn an_update_for_another_adapter_or_without_company_stores_nothing() {
    let fixture = Fixture::new();
    let other = ModelKey {
        adapter_version: 6,
        ..MODEL
    };
    let outbox = fixture.begin(1).unwrap();
    assert_eq!(
        outbox
            .sample_once(evaluated(other, &[1.0, 1.0]), 1, fresh_bytes)
            .err(),
        Some(Refusal::Update(Failure::Update(Rejection::Scope)))
    );
    assert_eq!(fixture.files(), names(["active"]));

    let alone = Fixture::new();
    let offer = Offer {
        participants: NonZeroU32::MIN,
        ..OFFER
    };
    let seat = Seat { slot: 0, ..SEAT };
    let outbox = Outbox::begin(&alone.0, MODEL, offer, seat, EVIDENCE, 1).unwrap();
    assert_eq!(
        outbox
            .sample_once(evaluated(MODEL, &[1.0, 1.0]), 1, fresh_bytes)
            .err(),
        Some(Refusal::Update(Failure::Cohort))
    );
    assert_eq!(alone.files(), names(["active"]));
}

#[test]
fn a_request_without_an_evaluated_change_is_not_stored() {
    let fixture = Fixture::new();
    let outbox = fixture.begin(1).unwrap();
    assert_eq!(outbox.seal(b"request", 1), Err(Refusal::Unevaluated));
    assert_eq!(outbox.sealed(1), Ok(None));
    assert_eq!(fixture.files(), names(["active"]));

    let sampled = Fixture::sampled();
    let outbox = sampled.begin(1).unwrap();
    assert_eq!(
        outbox.seal(&[], 1),
        Err(Refusal::Storage(io::ErrorKind::InvalidInput))
    );
    assert_eq!(outbox.seal(b"request", 1).unwrap(), b"request");
}

#[test]
fn noise_drawn_for_another_place_or_review_cannot_be_sent() {
    let source = Fixture::sampled();
    let sample = fs::read(source.0.join("8.sample")).unwrap();
    let mut other_round = OFFER;
    other_round.key.round = 9;
    let other_slot = Seat { slot: 2, ..SEAT };
    let other_roster = Seat {
        session: [9; 32],
        ..SEAT
    };
    for (offer, seat, evidence) in [
        (other_round, SEAT, EVIDENCE),
        (OFFER, other_slot, EVIDENCE),
        (OFFER, other_roster, EVIDENCE),
        (OFFER, SEAT, [5; 32]),
    ] {
        let fixture = Fixture::new();
        let outbox = Outbox::begin(&fixture.0, MODEL, offer, seat, evidence, 1).unwrap();
        let path = fixture.0.join(format!("{}.sample", offer.key.round));
        fs::write(path.with_extension("drawn"), []).unwrap();
        fs::write(&path, &sample).unwrap();
        let damaged = Refusal::Storage(io::ErrorKind::InvalidData);
        assert_eq!(outbox.seal(b"request", 1), Err(damaged));
        assert!(outbox.sampled(1).is_err());
    }
}

#[test]
fn lost_noise_after_a_request_ends_the_round_instead_of_drawing_again() {
    let fixture = Fixture::sent();
    fs::remove_file(fixture.0.join("8.sample")).unwrap();
    let outbox = fixture.begin(1).unwrap();
    let lost = Some(Refusal::Storage(io::ErrorKind::InvalidData));
    let update = || evaluated(MODEL, &[1.0, 1.0]);
    assert_eq!(outbox.sample_once(update(), 1, fresh_bytes).err(), lost);
    assert_eq!(outbox.sampled(1).err(), lost);
    assert_eq!(outbox.seal(b"other", 1).err(), lost);
    assert_eq!(outbox.sealed(1).err(), lost);
    assert_eq!(
        fixture.files(),
        names(["active", "8.drawn", "8.seal_started", "8.sealed"])
    );
}

#[test]
fn noise_lost_before_the_first_request_is_never_drawn_again() {
    let lost = Some(Refusal::Storage(io::ErrorKind::InvalidData));
    let update = || evaluated(MODEL, &[1.0, 1.0]);
    for restart in [false, true] {
        let fixture = Fixture::sampled();
        let mut outbox = fixture.begin(1).unwrap();
        fs::remove_file(fixture.0.join("8.sample")).unwrap();
        if restart {
            drop(outbox);
            outbox = fixture.begin(1).unwrap();
        }
        assert_eq!(outbox.sample_once(update(), 1, fresh_bytes).err(), lost);
        assert_eq!(outbox.sampled(1).err(), lost);
        assert_eq!(outbox.seal(b"request", 1).err(), lost);
        assert_eq!(outbox.sealed(1).err(), lost);
        assert!(!fixture.files().contains("8.sample"));
        assert!(!fixture.files().contains("8.sealed"));

        let mut next = OFFER;
        next.key.round = 9;
        let outbox = Outbox::begin(&fixture.0, MODEL, next, SEAT, EVIDENCE, 1).unwrap();
        assert_eq!(fixture.files(), names(["active"]));
        assert!(outbox.sample_once(update(), 1, fresh_bytes).is_ok());
    }
}

#[test]
fn noise_without_its_mark_is_a_damaged_record() {
    let fixture = Fixture::sampled();
    fs::remove_file(fixture.0.join("8.drawn")).unwrap();
    let outbox = fixture.begin(1).unwrap();
    let damaged = Some(Refusal::Storage(io::ErrorKind::InvalidData));
    let update = evaluated(MODEL, &[1.0, 1.0]);
    assert_eq!(outbox.sample_once(update, 1, fresh_bytes).err(), damaged);
    assert_eq!(outbox.seal(b"request", 1).err(), damaged);
    assert_eq!(fixture.files(), names(["active", "8.sample"]));
}

#[test]
fn damaged_records_stop_the_round_instead_of_drawing_noise_again() {
    let too_large = (RADIUS + NOISE_BOUND + 1).to_le_bytes();
    for values in [&[][..], &[0; 7], &[0; 12], &[too_large; 2].concat()] {
        let fixture = Fixture::sent();
        let damaged = [&fs::read(fixture.0.join("active")).unwrap(), values].concat();
        fs::write(fixture.0.join("8.sample"), &damaged).unwrap();
        let outbox = fixture.begin(1).unwrap();
        assert_eq!(
            outbox
                .sample_once(evaluated(MODEL, &[1.0, 1.0]), 1, fresh_bytes)
                .err(),
            Some(Refusal::Storage(io::ErrorKind::InvalidData))
        );
        assert_eq!(fs::read(fixture.0.join("8.sample")).unwrap(), damaged);
    }
    for remove in [false, true] {
        let fixture = Fixture::sent();
        let active = fixture.0.join("active");
        if remove {
            fs::remove_file(active).unwrap();
        } else {
            fs::write(active, [0; 9]).unwrap();
        }
        assert_eq!(
            fixture.begin(1).err(),
            Some(Refusal::Storage(io::ErrorKind::InvalidData))
        );
        assert!(fixture.files().contains("8.sealed"));
    }
}

#[test]
fn a_stop_while_writing_or_erasing_is_finished_on_the_next_start() {
    let fixture = Fixture::sent();
    fs::write(fixture.0.join("pending"), b"partial").unwrap();
    fs::write(fixture.0.join("8.closed"), []).unwrap();
    assert_eq!(fixture.begin(1).err(), Some(Refusal::Closed));
    assert!(!fixture.files().contains("8.sample"));
    assert!(!fixture.files().contains("8.sealed"));

    let fixture = Fixture::sampled();
    fs::write(fixture.0.join("pending"), b"partial").unwrap();
    let outbox = fixture.begin(1).unwrap();
    outbox.seal(b"request", 1).unwrap();
    assert_eq!(
        fixture.files(),
        names([
            "active",
            "8.drawn",
            "8.sample",
            "8.seal_started",
            "8.sealed"
        ])
    );
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_the_stored_noise_and_request() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::sent();
    let root = fixture.0.join("nested/outbox");
    Outbox::begin(&root, MODEL, OFFER, SEAT, EVIDENCE, 1).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&root), 0o700);
    for name in [
        "active",
        "lock",
        "8.drawn",
        "8.sample",
        "8.seal_started",
        "8.sealed",
    ] {
        assert_eq!(mode(&fixture.0.join(name)), 0o600);
    }
}

#[test]
fn losing_the_first_request_never_permits_a_replacement() {
    let fixture = Fixture::sent();
    fs::remove_file(fixture.0.join("8.sealed")).unwrap();
    let outbox = fixture.begin(2).unwrap();
    let damaged = Err(Refusal::Storage(io::ErrorKind::InvalidData));
    assert_eq!(outbox.seal(b"different request", 2), damaged);
    assert!(!fixture.0.join("8.sealed").exists());
    assert_eq!(
        outbox.sealed(2),
        Err(Refusal::Storage(io::ErrorKind::InvalidData))
    );
}

#[test]
fn a_truncated_first_request_is_not_a_request_or_an_invitation_to_seal_again() {
    let fixture = Fixture::sent();
    fs::write(fixture.0.join("8.sealed"), []).unwrap();
    let outbox = fixture.begin(2).unwrap();
    assert_eq!(
        outbox.sealed(2),
        Err(Refusal::Storage(io::ErrorKind::InvalidData))
    );
    assert_eq!(
        outbox.seal(b"different request", 2),
        Err(Refusal::Storage(io::ErrorKind::InvalidData))
    );
    assert_eq!(fs::read(fixture.0.join("8.sealed")).unwrap(), [] as [u8; 0]);
}

#[test]
fn a_restart_between_reserving_and_publishing_a_request_cannot_seal_again() {
    let fixture = Fixture::sampled();
    fs::write(fixture.0.join("8.seal_started"), []).unwrap();
    let outbox = fixture.begin(2).unwrap();
    assert_eq!(
        outbox.sealed(2),
        Err(Refusal::Storage(io::ErrorKind::InvalidData))
    );
    assert_eq!(
        outbox.seal(b"request", 2),
        Err(Refusal::Storage(io::ErrorKind::InvalidData))
    );
    assert!(!fixture.0.join("8.sealed").exists());
}

#[test]
fn an_existing_legacy_request_is_reserved_before_returning_its_bytes() {
    let fixture = Fixture::sent();
    let mark = fixture.0.join("8.seal_started");
    if mark.exists() {
        fs::remove_file(&mark).unwrap();
    }
    let outbox = fixture.begin(2).unwrap();
    assert_eq!(outbox.sealed(2).unwrap().unwrap(), b"first request");
    assert!(mark.exists());
    assert_eq!(outbox.seal(b"other", 2).unwrap(), b"first request");
    fs::remove_file(fixture.0.join("8.sealed")).unwrap();
    assert_eq!(
        outbox.seal(b"other", 2),
        Err(Refusal::Storage(io::ErrorKind::InvalidData))
    );
}

#[test]
fn a_seal_reservation_without_the_noise_record_never_draws_again() {
    let fixture = Fixture::new();
    let outbox = fixture.begin(1).unwrap();
    fs::write(fixture.0.join("8.seal_started"), []).unwrap();
    let result = outbox.sample_once(evaluated(MODEL, &[1.0, 1.0]), 2, |_| {
        panic!("must not draw noise again")
    });
    assert_eq!(
        result.err(),
        Some(Refusal::Storage(io::ErrorKind::InvalidData))
    );
}
