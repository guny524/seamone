//! Protects known changes as Flower 1.23 devices do, then opens only their sum.
use super::*;
use crate::{
    cohort::{Cohort, Device, Enrollment},
    inbox::{Inbox, MaskedRound, Receipt, Rejection},
};
use seamone_fl_contract::{ModelKey, RoundKey};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const OFFER: Offer = Offer {
    key: RoundKey {
        model: ModelKey {
            base: [1; 32],
            adapter_layout: [2; 32],
            adapter_version: 0,
        },
        round: 8,
    },
    coefficients: std::num::NonZeroU32::new(2).unwrap(),
    participants: std::num::NonZeroU32::new(3).unwrap(),
    expires_at_unix_seconds: u64::MAX,
};
const CHANGES: [[i32; 2]; 3] = [[5, -7], [-65_536, 65_568], [0, 1]];

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.tmp/sum-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn submitted(&self) -> MaskedRound {
        let round = MaskedRound::activate(&self.0, &cohort(OFFER, 0)).unwrap();
        for (slot, change) in (0..).zip(CHANGES) {
            submit(&round, OFFER, slot, &change).unwrap();
        }
        round
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn members(offer: Offer, first: u8) -> Vec<Device> {
    let count = u8::try_from(offer.participants.get()).unwrap();
    (0..count).map(|place| [first + place; 32]).collect()
}

/// A group whose devices all passed their own evaluation and joined.
pub(crate) fn cohort(offer: Offer, first: u8) -> Cohort {
    let devices = members(offer, first);
    let mut enrollment = Enrollment::open(
        offer.key,
        offer.coefficients,
        devices.clone(),
        offer.participants,
    )
    .unwrap();
    for device in devices {
        enrollment.join(device, offer.key).unwrap();
    }
    enrollment.close(offer.expires_at_unix_seconds).unwrap()
}

fn seed(slot: u32) -> Seed {
    std::array::from_fn(|index| {
        if index == 0 {
            7 + slot.to_le_bytes()[0]
        } else {
            0
        }
    })
}

fn seeds(offer: Offer) -> Vec<Seed> {
    (0..offer.participants.get()).map(seed).collect()
}

/// Shift the change, then add its private mask and one that only cancels in the sum.
fn protect(slot: u32, change: &[i32]) -> Vec<u32> {
    let shifted = change
        .iter()
        .map(|value| value.cast_unsigned().wrapping_add(SHIFT));
    let pairwise = (1..).map(|index: u32| index.wrapping_mul(0x9e37_79b9));
    std::iter::once(WEIGHT)
        .chain(shifted)
        .zip(PrivateMask::new(seed(slot)))
        .zip(pairwise)
        .map(|((value, mask), pair)| match slot {
            0 => value.wrapping_add(mask).wrapping_add(pair),
            1 => value.wrapping_add(mask).wrapping_sub(pair),
            _ => value.wrapping_add(mask),
        })
        .collect()
}

fn submit(
    round: &MaskedRound,
    offer: Offer,
    slot: u32,
    change: &[i32],
) -> Result<Receipt, Rejection> {
    let protected = protect(slot, change);
    round.accept(slot, offer, [9; 32], protected[0], &protected[1..])
}

/// Enroll a group, collect one protected change per device and open their sum.
pub(crate) fn collected(
    root: &Path,
    offer: Offer,
    changes: &[Vec<i32>],
) -> Result<SecureSum, Rejection> {
    let round = MaskedRound::activate(root, &cohort(offer, 0))?;
    for (slot, change) in (0..).zip(changes) {
        submit(&round, offer, slot, change)?;
    }
    round.finish(&seeds(offer))
}

/// The numbers come from `pseudo_rand_gen(seed, 1 << 32, [(1,), (207460,)])` of
/// Flower 1.23. The second seed makes the generator draw 2^32 - 1 at place 1091.
#[test]
fn private_masks_are_the_numbers_that_flower_draws() {
    let counting = std::array::from_fn(|index| u8::try_from(index).unwrap());
    let masks: Vec<_> = PrivateMask::new(counting).take(207_461).collect();
    for (place, expected) in [
        (0, 2_357_136_044),
        (1, 2_546_248_239),
        (2, 3_071_714_933),
        (623, 3_791_854_820),
        (624, 341_544_762),
        (625, 1_076_416_385),
        (207_460, 1_645_219_905),
    ] {
        assert_eq!(masks[place], expected);
    }
    let mut skipping = [0; 32];
    skipping[..4].copy_from_slice(&573_778_u32.to_le_bytes());
    let masks: Vec<_> = PrivateMask::new(skipping).skip(1090).take(3).collect();
    assert_eq!(masks, [562_488_180, 1_134_664_602, 1_032_311_764]);
}

#[test]
fn only_the_sum_of_a_complete_round_is_opened() {
    let fixture = Fixture::new();
    let round = fixture.submitted();
    let sum = round.finish(&seeds(OFFER)).unwrap();
    assert_eq!(sum.values(), [-65_531, 65_562]);
    assert_eq!(sum.offer(), OFFER);
    for (slot, change) in (0..).zip(CHANGES) {
        let mut alone = vec![0; 3];
        let stored = fs::read(fixture.0.join(format!("8-{slot}.slot"))).unwrap();
        add_unmasked(&mut alone, &stored[32..], seed(slot));
        let values = alone[1..].iter().map(|value| value.wrapping_sub(SHIFT));
        let own = values.map(u32::cast_signed).eq(change);
        assert_eq!(own, slot == 2, "only the third device has no pairwise mask");
    }
    let resumed = MaskedRound::resume(&fixture.0, OFFER, &members(OFFER, 0)).unwrap();
    assert_eq!(resumed.finish(&seeds(OFFER)), Ok(sum));
}

#[test]
fn a_round_with_a_missing_or_foreign_part_is_not_opened() {
    let fixture = Fixture::new();
    let round = MaskedRound::activate(&fixture.0, &cohort(OFFER, 0)).unwrap();
    assert_eq!(round.finish(&seeds(OFFER)), Err(Rejection::Incomplete));
    submit(&round, OFFER, 0, &CHANGES[0]).unwrap();
    submit(&round, OFFER, 1, &CHANGES[1]).unwrap();
    assert_eq!(round.finish(&seeds(OFFER)), Err(Rejection::Incomplete));
    submit(&round, OFFER, 2, &CHANGES[2]).unwrap();
    let right = seeds(OFFER);
    assert_eq!(round.finish(&right[..2]), Err(Rejection::Incomplete));
    let foreign = [right[0], right[1], seed(9)];
    assert_eq!(round.finish(&foreign), Err(Rejection::Unopened));
    assert!(round.finish(&right).is_ok());
}

#[test]
fn numbers_written_without_the_protocol_are_not_opened() {
    let fixture = Fixture::new();
    let round = MaskedRound::activate(&fixture.0, &cohort(OFFER, 0)).unwrap();
    for (slot, change) in (0..).zip(CHANGES) {
        let clear = change.map(i32::cast_unsigned);
        round.accept(slot, OFFER, [9; 32], WEIGHT, &clear).unwrap();
    }
    assert_eq!(round.finish(&seeds(OFFER)), Err(Rejection::Unopened));
}

#[test]
fn a_sum_beyond_what_the_devices_could_send_is_not_opened() {
    let limit = OFFER.sum_limit().unwrap();
    let opened = |first: [i32; 2]| {
        let fixture = Fixture::new();
        let changes = [first.to_vec(), vec![0, 0], vec![0, 0]];
        collected(&fixture.0, OFFER, &changes).map(|sum| sum.values().to_vec())
    };
    assert_eq!(opened([limit, -limit]), Ok(vec![limit, -limit]));
    for excessive in [
        [limit + 1, 0],
        [0, -limit - 1],
        [i32::MIN, 0],
        [0, i32::MAX],
    ] {
        assert_eq!(opened(excessive), Err(Rejection::Unopened));
    }
}

#[test]
fn a_round_that_enrollment_did_not_start_cannot_be_resumed() {
    let fixture = Fixture::new();
    let resume =
        |offer, first| MaskedRound::resume(&fixture.0, offer, &members(offer, first)).err();
    assert_eq!(resume(OFFER, 0), Some(Rejection::Scope));
    let round = fixture.submitted();
    let mut later = OFFER;
    later.key.round = 9;
    let mut shorter = OFFER;
    shorter.expires_at_unix_seconds -= 1;
    assert_eq!(resume(OFFER, 5), Some(Rejection::Scope));
    assert_eq!(resume(later, 0), Some(Rejection::Scope));
    assert_eq!(resume(shorter, 0), Some(Rejection::Scope));
    assert_eq!(resume(OFFER, 0), None);
    MaskedRound::activate(&fixture.0, &cohort(later, 0)).unwrap();
    assert_eq!(round.finish(&seeds(OFFER)), Err(Rejection::Scope));
}

#[test]
fn a_round_without_a_fixed_group_never_opens_for_a_secure_sum() {
    let fixture = Fixture::new();
    let ordinary = Inbox::activate(&fixture.0, OFFER).unwrap();
    for slot in 0..OFFER.participants.get() {
        assert_eq!(ordinary.accept(slot, OFFER, &[1, 2]), Ok(Receipt::Stored));
    }
    let enrolled = Fixture::new();
    enrolled.submitted();
    let group = members(OFFER, 0);
    let repeated = [&group[..], &group[..1]].concat();
    for roster in [&[][..], &group[..2], &repeated] {
        for root in [&fixture.0, &enrolled.0] {
            let resumed = MaskedRound::resume(root, OFFER, roster);
            assert_eq!(resumed.err(), Some(Rejection::Scope));
        }
    }
    let resumed = MaskedRound::resume(&fixture.0, OFFER, &group);
    assert_eq!(resumed.err(), Some(Rejection::Scope));
    assert!(MaskedRound::resume(&enrolled.0, OFFER, &group).is_ok());
}
