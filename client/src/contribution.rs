//! Local, fixed-point input to a future secure sum. Public-data experiment only.
//! Neither a wire format nor a calibrated differential privacy guarantee.
use crate::{AcceptedRound, LocalUpdate, Offer, PendingProtection, Rejection};
use num_traits::ToPrimitive;

/// Trial units are shared across clients, independent of the local vector.
pub const UNITS: i32 = 1 << 20;
pub const RADIUS: i32 = UNITS / 16;
const NOISE_BOUND: i32 = 32;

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
    /// Match a reloaded local update to this offer before consuming randomness.
    /// # Errors
    /// Rejects stale updates, invalid cohorts, unrepresentable values or failed entropy.
    pub fn sample_update(
        self,
        offer: Offer,
        update: LocalUpdate<'_>,
        slot: u32,
        now: u64,
    ) -> Result<NoisyUpdate, Failure> {
        self.prepare(offer, update, now)
            .map_err(Failure::Update)?
            .sample(slot, now)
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
    /// add independent centered binomial noise in integer units.
    /// # Errors
    /// Rejects expired offers, singleton or overflowing sums, unrepresentable
    /// contributions and any failure to obtain fresh operating-system randomness.
    pub fn sample(self, slot: u32, now: u64) -> Result<NoisyUpdate, Failure> {
        self.sample_with(slot, now, |bytes| {
            getrandom::fill(bytes).map_err(|_| Failure::Entropy)
        })
    }

    fn sample_with(
        self,
        slot: u32,
        now: u64,
        mut fill: impl FnMut(&mut [u8]) -> Result<(), Failure>,
    ) -> Result<NoisyUpdate, Failure> {
        let offer = self.offer();
        if offer.expired(now) {
            return Err(Failure::Expired);
        }
        if slot >= offer.participants.get() {
            return Err(Failure::Scope);
        }
        let count = i64::from(offer.participants.get());
        if count < 2 || count * i64::from(RADIUS + NOISE_BOUND) > i64::from(i32::MAX) {
            return Err(Failure::Cohort);
        }
        let mut values = quantize(self.coefficients())?;
        let mut random = [0_u8; 4096];
        for block in values.chunks_mut(random.len() / 8) {
            let bytes = &mut random[..block.len() * 8];
            fill(bytes)?;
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

fn quantize(input: &[f32]) -> Result<Vec<i32>, Failure> {
    let norm = l2_norm(input);
    if !norm.is_finite() || norm == 0.0 {
        return Err(Failure::Magnitude);
    }
    let scale = (f64::from(RADIUS) / norm).min(f64::from(UNITS));
    let mut remaining = i64::from(RADIUS).pow(2);
    let mut result = Vec::with_capacity(input.len());
    for &coefficient in input {
        let value = (f64::from(coefficient) * scale)
            .to_i32()
            .ok_or(Failure::Magnitude)?;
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
