//! Shared identity, fixed-point scale and quality verdicts for federated `LoRA` rounds.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod evaluation;

/// Integer steps per adapter coefficient, shared by every device and the server.
pub const UNITS: i32 = 1 << 20;
/// Largest L2 norm of one device's contribution before noise, in integer steps.
pub const RADIUS: i32 = UNITS / 16;
/// Largest noise magnitude a device adds to one coefficient, in integer steps.
pub const NOISE_BOUND: i32 = 32;

/// The adapter a device has installed and trains from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelKey {
    /// SHA-256 of the frozen base weights.
    pub base: [u8; 32],
    /// SHA-256 of the adapter tensor layout. The server averages coefficients one
    /// by one, so each of them must change the weights linearly: train one `LoRA`
    /// factor against a factor fixed by the base, or send the product of both.
    pub adapter_layout: [u8; 32],
    /// Round that released the installed adapter, zero before the first release.
    pub adapter_version: u64,
}

/// An offer or update scope for one version of one compatible adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundKey {
    pub model: ModelKey,
    pub round: u64,
}

/// Immutable coordinator settings. The upper time bound is exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub key: RoundKey,
    pub coefficients: core::num::NonZeroU32,
    pub participants: core::num::NonZeroU32,
    pub expires_at_unix_seconds: u64,
}

impl Offer {
    #[must_use]
    pub fn accepts_length(self, count: usize) -> bool {
        u32::try_from(count) == Ok(self.coefficients.get())
    }

    #[must_use]
    pub const fn expired(self, now_unix_seconds: u64) -> bool {
        now_unix_seconds >= self.expires_at_unix_seconds
    }

    /// Largest magnitude one summed coefficient can reach. A single participant
    /// has no sum to hide in, so it has no limit either.
    #[must_use]
    pub fn sum_limit(self) -> Option<i32> {
        i32::try_from(self.participants.get())
            .ok()
            .filter(|&count| count > 1)?
            .checked_mul(RADIUS + NOISE_BOUND)
    }
}

/// Convert integer steps back to an adapter coefficient.
#[must_use]
pub fn coefficient(steps: i32) -> f32 {
    let [a, b, c, d] = steps.to_be_bytes();
    let high = f32::from(i16::from_be_bytes([a, b])) * 65_536.0;
    (high + f32::from(u16::from_be_bytes([c, d]))) / 1_048_576.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_steps_return_to_the_coefficients_they_came_from() {
        for (steps, expected) in [
            (0, 0.0),
            (1, 1.0 / 1_048_576.0),
            (-1, -1.0 / 1_048_576.0),
            (UNITS, 1.0),
            (-UNITS, -1.0),
            (RADIUS, 0.062_5),
            (-65_537, -65_537.0 / 1_048_576.0),
            (i32::MIN, -2_048.0),
        ] {
            assert!(
                (coefficient(steps) - expected).abs() < f32::EPSILON * expected.abs().max(1e-9)
            );
        }
    }

    #[test]
    fn a_sum_needs_company_and_must_fit_the_signed_range() {
        let offer = |participants: u32| Offer {
            key: RoundKey {
                model: ModelKey {
                    base: [1; 32],
                    adapter_layout: [2; 32],
                    adapter_version: 0,
                },
                round: 1,
            },
            coefficients: 1_u32.try_into().unwrap(),
            participants: participants.try_into().unwrap(),
            expires_at_unix_seconds: 1,
        };
        assert_eq!(offer(1).sum_limit(), None);
        assert_eq!(offer(3).sum_limit(), Some(3 * (65_536 + 32)));
        assert_eq!(offer(32_752).sum_limit(), Some(32_752 * 65_568));
        assert_eq!(offer(32_753).sum_limit(), None);
        assert_eq!(offer(u32::MAX).sum_limit(), None);
    }
}
