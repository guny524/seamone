//! Opens the sum of a finished round from the masked vectors in the inbox.
//! The vectors follow Flower 1.23 `SecAgg+`. Pairwise masks cancel once every member
//! submitted, and the last protocol stage releases the seed of each private mask.
//! A member's own vector keeps its pairwise masks, so only the sum becomes clear.

use seamone_fl_contract::{Offer, UNITS};

#[cfg(test)]
pub(crate) mod tests;

/// Seed of one member's private mask, rebuilt from the shares of all members.
pub type Seed = [u8; 32];

/// The masked number before the values: the weight of one device in the mean.
const WEIGHT: u32 = UNITS.unsigned_abs() / 4;
/// Every device adds this to each value, so that no number is negative.
const SHIFT: u32 = UNITS.unsigned_abs() / 8;

/// The sum of one round that all members of its fixed group submitted and opened.
/// `MaskedRound::finish` is the only way to get one.
///
/// ```
/// use seamone_server::{inbox::MaskedRound, secure_sum::{SecureSum, Seed}};
///
/// fn finish(round: &MaskedRound, seeds: &[Seed]) -> Option<SecureSum> {
///     round.finish(seeds).ok()
/// }
/// ```
///
/// ```compile_fail,E0451
/// use seamone_fl_contract::Offer;
/// use seamone_server::secure_sum::SecureSum;
///
/// fn invent(offer: Offer, values: Vec<i32>) -> SecureSum {
///     SecureSum { offer, values }
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct SecureSum {
    offer: Offer,
    values: Vec<i32>,
}

impl SecureSum {
    #[must_use]
    pub const fn offer(&self) -> Offer {
        self.offer
    }

    /// The summed changes in integer steps.
    #[must_use]
    pub fn values(&self) -> &[i32] {
        &self.values
    }

    /// Other seeds or vectors leave numbers spread over the whole 32-bit range, so
    /// they fail the weight or the largest sum that these devices could send.
    pub(crate) fn from_total(offer: Offer, total: &[u32]) -> Option<Self> {
        let limit = offer.sum_limit()?.unsigned_abs();
        let members = offer.participants.get();
        let (weight, values) = total.split_first()?;
        let shift = members.wrapping_mul(SHIFT);
        let values: Vec<_> = values
            .iter()
            .map(|value| value.wrapping_sub(shift).cast_signed())
            .collect();
        let possible = *weight == members.wrapping_mul(WEIGHT)
            && offer.accepts_length(values.len())
            && values.iter().all(|value| value.unsigned_abs() <= limit);
        possible.then_some(Self { offer, values })
    }
}

/// Add one member's weight and values without their private mask.
pub(crate) fn add_unmasked(total: &mut [u32], stored: &[u8], seed: Seed) {
    let words = stored.as_chunks::<4>().0.iter();
    for ((sum, word), mask) in total.iter_mut().zip(words).zip(PrivateMask::new(seed)) {
        *sum = sum
            .wrapping_add(u32::from_le_bytes(*word))
            .wrapping_sub(mask);
    }
}

const STATE: usize = 624;

/// Flower draws masks below 2^32 - 1 from `NumPy`'s MT19937 with a folded seed.
struct PrivateMask {
    state: [u32; STATE],
    used: usize,
}

impl PrivateMask {
    fn new(seed: Seed) -> Self {
        let words = seed.as_chunks::<4>().0.iter().copied();
        let mut word = words
            .map(u32::from_le_bytes)
            .fold(0, |folded, word| folded ^ word);
        let mut state = [0; STATE];
        for (place, index) in state.iter_mut().zip(1..) {
            *place = word;
            word = (word ^ (word >> 30))
                .wrapping_mul(1_812_433_253)
                .wrapping_add(index);
        }
        Self { state, used: STATE }
    }

    fn refill(&mut self) {
        for index in 0..STATE {
            let high = self.state[index] & 0x8000_0000;
            let low = self.state[(index + 1) % STATE] & 0x7fff_ffff;
            let twist = if low & 1 == 0 { 0 } else { 0x9908_b0df };
            self.state[index] = self.state[(index + 397) % STATE] ^ ((high | low) >> 1) ^ twist;
        }
        self.used = 0;
    }

    fn word(&mut self) -> u32 {
        if self.used == STATE {
            self.refill();
        }
        let mut word = self.state[self.used];
        self.used += 1;
        word ^= word >> 11;
        word ^= (word << 7) & 0x9d2c_5680;
        word ^= (word << 15) & 0xefc6_0000;
        word ^ (word >> 18)
    }
}

impl Iterator for PrivateMask {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        loop {
            let word = self.word();
            if word != u32::MAX {
                return Some(word);
            }
        }
    }
}
