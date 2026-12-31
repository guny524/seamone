//! Local, fixed-point input to a future secure sum. Public-data experiment only.
//! Neither a wire format nor a calibrated differential privacy guarantee.
use crate::{AcceptedRound, Offer, PendingProtection, Rejection, evaluation::EvaluatedUpdate};
pub use seamone_fl_contract::{NOISE_BOUND, RADIUS, UNITS};
use std::io;

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Update(Rejection),
    Cohort,
    Scope,
    Magnitude,
    Entropy,
    Expired,
}

impl AcceptedRound {
    /// Match an evaluated local update to this offer before consuming randomness.
    /// The outbox calls this once per round, so that a retry never draws new noise.
    pub(crate) fn sample_update(
        self,
        evaluated: EvaluatedUpdate<'_>,
        slot: u32,
        now: u64,
        entropy: impl FnMut(&mut [u8]) -> io::Result<()>,
    ) -> Result<NoisyUpdate, Failure> {
        self.prepare(self.0, evaluated.update, now)
            .map_err(Failure::Update)?
            .sample(slot, now, entropy)
    }
}

/// Reuse this sample when retrying the same request. The values are private
/// device data until processed by a secure aggregation protocol.
pub struct NoisyUpdate {
    offer: Offer,
    slot: u32,
    values: Option<Vec<i32>>,
}

impl NoisyUpdate {
    pub(crate) const fn restore(offer: Offer, slot: u32, values: Vec<i32>) -> Self {
        Self {
            offer,
            slot,
            values: Some(values),
        }
    }

    #[must_use]
    pub const fn offer(&self) -> Offer {
        self.offer
    }

    /// Borrow the same sample for each local aggregation attempt.
    /// # Errors
    /// Rejects any change in offer or participant and checks the deadline again.
    pub fn local_input(&mut self, offer: Offer, slot: u32, now: u64) -> Result<&[i32], Failure> {
        if self.offer.expired(now) {
            self.values = None;
        }
        if offer != self.offer || slot != self.slot {
            return Err(Failure::Scope);
        }
        self.values.as_deref().ok_or(Failure::Expired)
    }
}

impl PendingProtection<'_> {
    /// Clip one complete device contribution, quantize towards zero, then
    /// add independent centered binomial noise in integer units. Rejects expired
    /// offers, singleton or overflowing sums, unrepresentable contributions and
    /// any failure of the caller's randomness.
    fn sample(
        self,
        slot: u32,
        now: u64,
        mut entropy: impl FnMut(&mut [u8]) -> io::Result<()>,
    ) -> Result<NoisyUpdate, Failure> {
        let offer = self.offer();
        if offer.expired(now) {
            return Err(Failure::Expired);
        }
        if slot >= offer.participants.get() {
            return Err(Failure::Scope);
        }
        offer.sum_limit().ok_or(Failure::Cohort)?;
        let mut values = quantize(self.coefficients())?;
        let mut random = [0_u8; 4096];
        for block in values.chunks_mut(random.len() / 8) {
            let bytes = &mut random[..block.len() * 8];
            entropy(bytes).map_err(|_| Failure::Entropy)?;
            for (value, bits) in block.iter_mut().zip(bytes.as_chunks::<8>().0) {
                let ones = u64::from_le_bytes(*bits).count_ones();
                *value += i32::try_from(ones).map_err(|_| Failure::Entropy)? - NOISE_BOUND;
            }
        }
        Ok(NoisyUpdate {
            offer,
            slot,
            values: Some(values),
        })
    }
}

/// Kahan summation keeps small terms from disappearing as the norm grows.
fn l2_norm(input: &[f32]) -> f64 {
    let mut sum = 0.0;
    let mut correction = 0.0;
    for &value in input {
        let term = f64::from(value).powi(2) - correction;
        let next = sum + term;
        correction = (next - sum) - term;
        sum = next;
    }
    sum.sqrt()
}

/// Drop the fraction. Values outside the range of symmetric 32-bit integers have none.
fn truncate(value: f64) -> Option<i32> {
    const FRACTION_BITS: u32 = f64::MANTISSA_DIGITS - 1;
    let magnitude = value.abs();
    if magnitude < 1.0 {
        return Some(0);
    }
    let bits = magnitude.to_bits();
    let fraction_left = (1023 + u64::from(FRACTION_BITS)).checked_sub(bits >> FRACTION_BITS)?;
    let significand = (bits & ((1 << FRACTION_BITS) - 1)) | (1 << FRACTION_BITS);
    let whole = i32::try_from(significand >> fraction_left).ok()?;
    Some(if value.is_sign_negative() {
        -whole
    } else {
        whole
    })
}

pub(crate) fn quantize(input: &[f32]) -> Result<Vec<i32>, Failure> {
    let norm = l2_norm(input);
    if !norm.is_finite() || norm == 0.0 {
        return Err(Failure::Magnitude);
    }
    let scale = (f64::from(RADIUS) / norm).min(f64::from(UNITS));
    let mut remaining = i64::from(RADIUS).pow(2);
    let mut result = Vec::with_capacity(input.len());
    for &coefficient in input {
        let value = truncate(f64::from(coefficient) * scale).ok_or(Failure::Magnitude)?;
        remaining -= i64::from(value).pow(2);
        if remaining < 0 {
            return Err(Failure::Magnitude);
        }
        result.push(value);
    }
    if result.iter().all(|&value| value == 0) {
        return Err(Failure::Magnitude);
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
