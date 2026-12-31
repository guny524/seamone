use super::*;
use crate::secure_sum::tests::cohort;
use seamone_fl_contract::{ModelKey, RoundKey};
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

const PLAN: Offer = Offer {
    key: RoundKey {
        model: ModelKey {
            base: [1; 32],
            adapter_layout: [2; 32],
            adapter_version: 0,
        },
        round: 8,
    },
    participants: std::num::NonZeroU32::new(3).unwrap(),
    coefficients: std::num::NonZeroU32::new(2).unwrap(),
    expires_at_unix_seconds: u64::MAX,
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.tmp/round-tests");
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn open(&self) -> Inbox {
        Inbox::activate(&self.0, PLAN).unwrap()
    }

    fn slots(&self) -> usize {
        fs::read_dir(&self.0)
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "slot")
            })
            .count()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn masked_retries_bind_group_weight_frame_and_values() {
    let dir = Fixture::new();
    let open = || MaskedRound::activate(&dir.0, &cohort(PLAN, 5)).unwrap();
    let submit = |digest, weight, data: &[u32]| open().accept(1, PLAN, digest, weight, data);
    assert_eq!(submit([4; 32], 6, &[7]), Err(Rejection::Shape));
    assert_eq!(submit([4; 32], 6, &[7, 8]), Ok(Receipt::Stored));
    assert_eq!(submit([4; 32], 6, &[7, 8]), Ok(Receipt::AlreadyStored));
    assert_eq!(submit([3; 32], 6, &[7, 8]), Err(Rejection::Conflict));
    assert_eq!(submit([4; 32], 9, &[7, 8]), Err(Rejection::Conflict));
    assert_eq!(submit([4; 32], 6, &[8, 7]), Err(Rejection::Conflict));
    assert!(matches!(
        MaskedRound::activate(&dir.0, &cohort(PLAN, 0)),
        Err(Rejection::Scope)
    ));
    assert_eq!(Inbox::activate(&dir.0, PLAN).err(), Some(Rejection::Scope));
    assert_eq!(dir.slots(), 1);
    assert_eq!(submit([4; 32], 6, &[7, 8]), Ok(Receipt::AlreadyStored));
}

#[test]
fn changing_admission_format_requires_a_new_round() {
    let dir = Fixture::new();
    let next = |number| Offer {
        key: RoundKey {
            round: number,
            ..PLAN.key
        },
        ..PLAN
    };
    let first = dir.open();
    assert_eq!(
        MaskedRound::activate(&dir.0, &cohort(PLAN, 0)).err(),
        Some(Rejection::Scope)
    );
    let second = MaskedRound::activate(&dir.0, &cohort(next(9), 0)).unwrap();
    assert_eq!(first.accept(0, PLAN, &[1, 2]), Err(Rejection::Scope));
    assert_eq!(
        second.accept(0, next(9), [4; 32], 1, &[1, 2]),
        Ok(Receipt::Stored)
    );
    let third = Inbox::activate(&dir.0, next(10)).unwrap();
    assert_eq!(
        second.accept(0, next(9), [4; 32], 1, &[1, 2]),
        Err(Rejection::Scope)
    );
    assert_eq!(third.accept(0, next(10), &[1, 2]), Ok(Receipt::Stored));
    assert_eq!(dir.slots(), 2);
}

#[test]
fn a_round_record_names_how_its_slots_were_assigned() {
    let ordinary = descriptor(PLAN, Admission::AnySlot);
    assert_ne!(ordinary, descriptor(PLAN, Admission::Group(&[])));
    let group = cohort(PLAN, 5);
    let enrolled = descriptor(PLAN, Admission::Group(group.members()));
    assert!(!enrolled.starts_with(&ordinary));
}

#[test]
fn lost_ack_and_restart_do_not_append_a_second_contribution() {
    let dir = Fixture::new();
    let data = [u32::MAX, 31];
    assert_eq!(dir.open().accept(2, PLAN, &data), Ok(Receipt::Stored));
    let reopened = dir.open();
    assert_eq!(reopened.accept(2, PLAN, &data), Ok(Receipt::AlreadyStored));
    assert_eq!(reopened.accept(2, PLAN, &[2, 3]), Err(Rejection::Conflict));
    assert_eq!(dir.slots(), 1);
    assert_eq!(reopened.accept(0, PLAN, &data), Ok(Receipt::Stored));
    assert_eq!(dir.slots(), 2);
    assert_eq!(
        fs::read(dir.0.join("8-2.slot")).unwrap(),
        [255, 255, 255, 255, 31, 0, 0, 0]
    );
}

#[test]
fn concurrent_identical_submissions_have_exactly_one_winner() {
    let dir = Fixture::new();
    let barrier = Barrier::new(8);
    let receipts = thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let inbox = dir.open();
                    barrier.wait();
                    inbox.accept(1, PLAN, &[5, 6]).unwrap()
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        receipts.iter().filter(|r| **r == Receipt::Stored).count(),
        1
    );
    assert_eq!(dir.slots(), 1);
}

#[test]
fn concurrent_different_payloads_cannot_replace_the_first_submission() {
    let dir = Fixture::new();
    let barrier = Barrier::new(2);
    let results = thread::scope(|scope| {
        let submit = |payload: [u32; 2]| {
            let inbox = dir.open();
            barrier.wait();
            (payload, inbox.accept(1, PLAN, &payload))
        };
        let a = scope.spawn(move || submit([8, 3]));
        let b = scope.spawn(move || submit([1, 5]));
        [a.join().unwrap(), b.join().unwrap()]
    });
    let reopened = dir.open();
    let mut stored = 0;
    for (payload, result) in results {
        let retry = reopened.accept(1, PLAN, &payload);
        if result == Ok(Receipt::Stored) {
            stored += 1;
            assert_eq!(retry, Ok(Receipt::AlreadyStored));
        } else {
            assert_eq!(result, Err(Rejection::Conflict));
            assert_eq!(retry, Err(Rejection::Conflict));
        }
    }
    assert_eq!(stored, 1);
    assert_eq!(dir.slots(), 1);
}

#[test]
fn wrong_identity_length_slot_or_deadline_cannot_consume_a_slot() {
    let dir = Fixture::new();
    let inbox = dir.open();
    let model = PLAN.key.model;
    for other in [
        ModelKey {
            base: [9; 32],
            ..model
        },
        ModelKey {
            adapter_layout: [9; 32],
            ..model
        },
    ] {
        let offer = Offer {
            key: RoundKey {
                model: other,
                ..PLAN.key
            },
            ..PLAN
        };
        assert_eq!(inbox.accept(0, offer, &[1, 2]), Err(Rejection::Scope));
        assert_eq!(Inbox::activate(&dir.0, offer).err(), Some(Rejection::Scope));
    }
    for offer in [
        Offer {
            key: RoundKey {
                round: 7,
                ..PLAN.key
            },
            ..PLAN
        },
        Offer {
            participants: 4_u32.try_into().unwrap(),
            ..PLAN
        },
        Offer {
            coefficients: 3_u32.try_into().unwrap(),
            ..PLAN
        },
        Offer {
            expires_at_unix_seconds: 5,
            ..PLAN
        },
    ] {
        assert_eq!(inbox.accept(0, offer, &[1, 2]), Err(Rejection::Scope));
        assert_eq!(Inbox::activate(&dir.0, offer).err(), Some(Rejection::Scope));
    }
    for bad in [&[][..], &[1], &[1, 2, 3]] {
        assert_eq!(inbox.accept(0, PLAN, bad), Err(Rejection::Shape));
    }
    assert_eq!(inbox.accept(3, PLAN, &[1, 2]), Err(Rejection::Slot));
    assert_eq!(dir.slots(), 0);
}

#[test]
fn an_expired_successor_cannot_close_an_active_round() {
    let dir = Fixture::new();
    let live = dir.open();
    let expired = Offer {
        key: RoundKey {
            round: 9,
            ..PLAN.key
        },
        expires_at_unix_seconds: 1,
        ..PLAN
    };
    assert_eq!(
        Inbox::activate(&dir.0, expired).err(),
        Some(Rejection::Expired)
    );
    assert_eq!(live.accept(0, PLAN, &[7, 9]), Ok(Receipt::Stored));
}

#[test]
fn leftover_staging_path_cannot_truncate_a_committed_slot() {
    let dir = Fixture::new();
    let live = dir.open();
    assert_eq!(live.accept(0, PLAN, &[8, 1]), Ok(Receipt::Stored));
    fs::hard_link(dir.0.join("8-0.slot"), dir.0.join("pending")).unwrap();
    assert_eq!(live.accept(1, PLAN, &[4, 6]), Ok(Receipt::Stored));
    assert_eq!(live.accept(0, PLAN, &[8, 1]), Ok(Receipt::AlreadyStored));
}

#[test]
fn a_new_round_closes_previously_open_connections() {
    let dir = Fixture::new();
    let previous = dir.open();
    let next = Offer {
        key: RoundKey {
            round: 9,
            ..PLAN.key
        },
        ..PLAN
    };
    let current = Inbox::activate(&dir.0, next).unwrap();
    assert_eq!(previous.accept(0, PLAN, &[8, 8]), Err(Rejection::Scope));
    assert_eq!(current.accept(0, PLAN, &[8, 8]), Err(Rejection::Scope));
    assert_eq!(Inbox::activate(&dir.0, PLAN).err(), Some(Rejection::Scope));
    assert_eq!(current.accept(0, next, &[8, 8]), Ok(Receipt::Stored));
    assert_eq!(dir.slots(), 1);
}

#[test]
fn an_observed_deadline_stays_closed_across_clock_rollback_and_restart() {
    let dir = Fixture::new();
    let inbox = dir.open();
    let end = PLAN.expires_at_unix_seconds;
    assert_eq!(
        inbox.receive(0, PLAN, &[1, 2], || Ok(end)),
        Err(Rejection::Expired)
    );
    assert_eq!(
        inbox.receive(0, PLAN, &[1, 2], || Ok(end - 1)),
        Err(Rejection::Expired)
    );
    drop(inbox);
    assert_eq!(
        Inbox::activate(&dir.0, PLAN).err(),
        Some(Rejection::Expired)
    );
    assert_eq!(dir.slots(), 0);
    let next = Offer {
        key: RoundKey {
            round: 9,
            ..PLAN.key
        },
        ..PLAN
    };
    assert_eq!(
        Inbox::activate(&dir.0, next)
            .unwrap()
            .accept(0, next, &[1, 2]),
        Ok(Receipt::Stored)
    );
}

#[test]
fn expiry_while_writing_and_failed_clocks_leave_no_contribution() {
    let dir = Fixture::new();
    let offer = PLAN;
    let end = offer.expires_at_unix_seconds;
    let inbox = Inbox::activate(&dir.0, offer).unwrap();
    let time = Cell::new(end - 1);
    assert_eq!(
        inbox.receive(0, offer, &[9, 9], || Err(Rejection::Clock)),
        Err(Rejection::Clock)
    );
    assert_eq!(
        inbox.receive(0, offer, &[9, 9], || Ok(time.replace(end))),
        Err(Rejection::Expired)
    );
    assert!(!dir.0.join("pending").exists());
    assert_eq!(
        inbox.receive(0, offer, &[9, 9], || Ok(end - 1)),
        Err(Rejection::Expired)
    );
    assert_eq!(dir.slots(), 0);
}

#[test]
fn a_retry_after_expiry_cannot_reopen_a_slot() {
    let dir = Fixture::new();
    let inbox = dir.open();
    let offer = PLAN;
    let end = offer.expires_at_unix_seconds;
    assert_eq!(
        inbox.receive(0, offer, &[9, 9], || Ok(end - 1)),
        Ok(Receipt::Stored)
    );
    assert_eq!(
        inbox.receive(0, offer, &[9, 9], || Ok(end)),
        Err(Rejection::Expired)
    );
    assert_eq!(
        inbox.receive(0, offer, &[9, 9], || Ok(end - 1)),
        Err(Rejection::Expired)
    );
    assert_eq!(dir.slots(), 1);
}

#[test]
fn truncated_storage_or_interrupted_write_never_counts_as_a_retry() {
    let dir = Fixture::new();
    let inbox = dir.open();
    fs::write(dir.0.join("pending"), [7]).unwrap();
    assert_eq!(inbox.accept(0, PLAN, &[7, 1]), Ok(Receipt::Stored));
    fs::write(dir.0.join("8-0.slot"), [7]).unwrap();
    assert_eq!(
        inbox.accept(0, PLAN, &[7, 1]),
        Err(Rejection::Storage(io::ErrorKind::InvalidData))
    );
    fs::remove_file(dir.0.join("active")).unwrap();
    assert_eq!(Inbox::activate(&dir.0, PLAN).err(), Some(Rejection::Scope));
}
