use super::*;
use crate::{AcceptedRound, LocalUpdate, ModelKey, RoundKey, fresh_bytes};

fn pending(values: &[f32], participants: u32) -> PendingProtection<'_> {
    let model = ModelKey {
        base: [1; 32],
        adapter_layout: [2; 32],
        adapter_version: 0,
    };
    let offer = Offer {
        key: RoundKey { model, round: 3 },
        coefficients: u32::try_from(values.len()).unwrap().try_into().unwrap(),
        participants: participants.try_into().unwrap(),
        expires_at_unix_seconds: 10,
    };
    let local = LocalUpdate::check(model, values.len(), values).unwrap();
    AcceptedRound::accept(model, values.len(), offer, 6)
        .unwrap()
        .prepare(offer, local, 8)
        .unwrap()
}

#[test]
fn clips_the_whole_vector_and_truncates_towards_zero() {
    assert_eq!(quantize(&[3.0, -4.0]).unwrap(), [39_321, -52_428]);
    assert_eq!(
        quantize(&[0.031_25, -0.015_625]).unwrap(),
        [32_768, -16_384]
    );
    assert_eq!(quantize(&[f32::MAX]).unwrap(), [RADIUS]);
    let values = quantize(&[f32::MAX; 4096]).unwrap();
    assert_eq!(
        values.iter().map(|&x| i64::from(x).pow(2)).sum::<i64>(),
        i64::from(RADIUS).pow(2)
    );
    for invalid in [0.0, f32::MIN_POSITIVE, f32::NAN, f32::INFINITY] {
        assert_eq!(quantize(&[invalid]), Err(Failure::Magnitude));
    }
}

#[test]
fn truncation_drops_the_fraction_and_refuses_what_an_integer_cannot_hold() {
    for (value, whole) in [
        (0.0, 0),
        (-0.0, 0),
        (f64::MIN_POSITIVE, 0),
        (0.999_999_999, 0),
        (-0.999_999_999, 0),
        (1.0, 1),
        (-1.0, -1),
        (1.999_999_999, 1),
        (-2.5, -2),
        (65_535.999, 65_535),
        (-65_536.0, -65_536),
        (2_147_483_647.9, i32::MAX),
        (-2_147_483_647.9, -i32::MAX),
    ] {
        assert_eq!(truncate(value), Some(whole), "{value}");
    }
    for value in [
        2_147_483_648.0,
        -2_147_483_649.0,
        4_503_599_627_370_496.0,
        9_007_199_254_740_992.0,
        f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ] {
        assert_eq!(truncate(value), None, "{value}");
    }
}

#[test]
fn the_last_small_coordinate_still_contributes_to_a_large_vector_norm() {
    let coefficient = f32::from_bits(0x3f80_00ff);
    let mut input = vec![coefficient; (1 << 24) + 1];
    *input.last_mut().unwrap() = coefficient / 16.0;
    let quantized = quantize(&input).unwrap();
    assert_eq!(quantized[0], 15);
    assert_eq!(quantized.last(), Some(&0));
}

#[test]
fn every_coordinate_gets_a_distinct_word_including_the_last_partial_block() {
    let values = [1.0; 515];
    let mut expected = quantize(&values).unwrap();
    let mut calls = 0;
    let mut sample = pending(&values, 3)
        .sample(0, 9, |bytes| {
            calls += 1;
            bytes.fill(0x55);
            if calls == 2 {
                assert_eq!(bytes.len(), 24);
                bytes[..8].fill(0);
                bytes[16..].fill(255);
            }
            Ok(())
        })
        .unwrap();
    expected[512] -= 32;
    expected[514] += 32;
    assert_eq!(calls, 2);
    assert_eq!(sample.local_input(sample.offer(), 0, 9).unwrap(), expected);
}

#[test]
fn three_local_vectors_share_one_scale_and_the_same_signed_sum_range() {
    let mut sums = [0_i32; 2];
    for (slot, vector, pattern) in [
        (0, [3.0, -4.0], 0x00),
        (1, [-0.031_25, 0.015_625], 0x55),
        (2, [0.0, 1.0], 0xff),
    ] {
        let mut trial = pending(&vector, 3)
            .sample(slot, 8, |bytes| {
                bytes.fill(pattern);
                Ok(())
            })
            .unwrap();
        let local = trial.local_input(trial.offer(), slot, 9).unwrap();
        for (sum, x) in sums.iter_mut().zip(local) {
            *sum = sum.checked_add(*x).unwrap();
        }
    }
    assert_eq!(sums, [39_321 - 32_768, -52_428 + 16_384 + 65_536]);
}

#[test]
fn randomness_failure_on_the_last_block_does_not_release_a_prefix() {
    let mut calls = 0;
    let result = pending(&[1.0; 513], 3).sample(0, 9, |bytes| {
        calls += 1;
        bytes.fill(0);
        if calls == 2 {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(())
    });
    assert_eq!(calls, 2);
    assert_eq!(result.err(), Some(Failure::Entropy));
}

#[test]
fn invalid_rounds_never_consume_randomness() {
    let limit = u32::try_from(i32::MAX / (RADIUS + NOISE_BOUND)).unwrap();
    for count in [1, limit + 1, u32::MAX] {
        let result = pending(&[1.0], count).sample(0, 9, |_| unreachable!());
        assert_eq!(result.err(), Some(Failure::Cohort));
    }
    assert_eq!(
        pending(&[1.0], limit)
            .sample(0, 10, |_| unreachable!())
            .err(),
        Some(Failure::Expired)
    );
    let mut positive = pending(&[1.0], limit)
        .sample(0, 9, |buf| {
            buf.fill(255);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        positive.local_input(positive.offer(), 0, 9).unwrap(),
        [RADIUS + NOISE_BOUND]
    );
}

#[test]
fn samples_from_fresh_bytes_differ_and_stay_bounded() {
    let values = [0.125; 1024];
    let expected = quantize(&values).unwrap();
    let mut first = pending(&values, 3).sample(0, 9, fresh_bytes).unwrap();
    let mut second = pending(&values, 3).sample(0, 9, fresh_bytes).unwrap();
    assert_eq!(first.offer(), second.offer());
    let input = first.local_input(first.offer(), 0, 9).unwrap();
    assert_ne!(input, second.local_input(second.offer(), 0, 9).unwrap());
    for (observed, center) in input.iter().zip(expected) {
        assert!((observed - center).abs() <= NOISE_BOUND);
    }
}

#[test]
fn resampling_is_unnecessary_and_a_different_slot_or_round_cannot_reuse_input() {
    assert_eq!(
        pending(&[1.0], 3).sample(3, 9, |_| unreachable!()).err(),
        Some(Failure::Scope)
    );
    let mut sample = pending(&[1.0], 3).sample(2, 8, fresh_bytes).unwrap();
    let offer = sample.offer();
    let other = Offer {
        key: RoundKey {
            round: 4,
            ..offer.key
        },
        ..offer
    };
    let first = sample.local_input(offer, 2, 8).unwrap().to_vec();
    assert_eq!(sample.local_input(offer, 2, 9), Ok(first.as_slice()));
    assert_eq!(sample.local_input(offer, 1, 9), Err(Failure::Scope));
    assert_eq!(sample.local_input(other, 2, 9), Err(Failure::Scope));
    assert_eq!(sample.local_input(offer, 2, 10), Err(Failure::Expired));
    assert_eq!(sample.local_input(offer, 2, 9), Err(Failure::Expired));
}
