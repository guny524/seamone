//! Selects federated rounds compatible with a device's installed model and adapter.

#![cfg_attr(not(any(unix, windows)), no_std)]
#![forbid(unsafe_code)]

#[cfg(any(unix, windows))]
pub mod contribution;
#[cfg(any(unix, windows))]
pub mod evaluation;
#[cfg(any(unix, windows))]
pub mod outbox;

pub use seamone_fl_contract::{ModelKey, Offer, RoundKey};

#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    Scope,
    Shape,
    NonFinite,
    Expired,
}

#[cfg(all(test, any(unix, windows)))]
fn fresh_bytes(bytes: &mut [u8]) -> std::io::Result<()> {
    use std::{
        hash::{BuildHasher, RandomState},
        io::Read,
    };
    bytes.chunks_mut(8).try_for_each(|chunk| {
        let word = RandomState::new().hash_one(0).to_le_bytes();
        word.as_slice().read_exact(chunk)
    })
}

/// A checked local factor. This type has no wire representation.
#[derive(Debug)]
pub struct LocalUpdate<'a> {
    installed: ModelKey,
    values: &'a [f32],
}

impl<'a> LocalUpdate<'a> {
    /// Validate the factor against the local decoder before saving it.
    /// # Errors
    /// Rejects empty or truncated tensors, extra coefficients and non-finite values.
    pub fn check(
        installed: ModelKey,
        expected: usize,
        values: &'a [f32],
    ) -> Result<Self, Rejection> {
        if expected == 0 || values.len() != expected || u32::try_from(expected).is_err() {
            return Err(Rejection::Shape);
        }
        if !values.iter().all(|value| value.is_finite()) {
            return Err(Rejection::NonFinite);
        }
        Ok(Self { installed, values })
    }

    #[must_use]
    pub const fn model(&self) -> ModelKey {
        self.installed
    }
}

/// A borrowed factor scoped to a round, still local and awaiting protection.
pub struct PendingProtection<'a> {
    offer: Offer,
    update: LocalUpdate<'a>,
}

impl PendingProtection<'_> {
    #[must_use]
    pub const fn offer(&self) -> Offer {
        self.offer
    }

    #[must_use]
    pub const fn coefficients(&self) -> &[f32] {
        self.update.values
    }
}

/// A round whose model and adapter layout match the installed artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceptedRound(Offer);

impl AcceptedRound {
    /// Check the installed model and local tensor length before participating.
    /// # Errors
    /// Rejects a different model or layout, an expired round or a wrong length.
    pub fn accept(
        installed: ModelKey,
        local_count: usize,
        offer: Offer,
        now_unix_seconds: u64,
    ) -> Result<Self, Rejection> {
        if installed != offer.key.model {
            return Err(Rejection::Scope);
        }
        if offer.expired(now_unix_seconds) {
            return Err(Rejection::Expired);
        }
        if !offer.accepts_length(local_count) {
            return Err(Rejection::Shape);
        }
        Ok(Self(offer))
    }

    /// Identifies the round that a later local update belongs to.
    #[must_use]
    pub const fn update_scope(self) -> RoundKey {
        self.0.key
    }

    /// Bind the reloaded update to the selected round before local protection.
    /// # Errors
    /// Rejects a changed model, layout, round, wrong length or elapsed deadline.
    pub fn prepare(
        self,
        offer: Offer,
        update: LocalUpdate<'_>,
        now_unix_seconds: u64,
    ) -> Result<PendingProtection<'_>, Rejection> {
        if self.0 != offer {
            return Err(Rejection::Scope);
        }
        Self::accept(
            update.installed,
            update.values.len(),
            offer,
            now_unix_seconds,
        )?;
        Ok(PendingProtection { offer, update })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: ModelKey = ModelKey {
        base: [1; 32],
        adapter_layout: [2; 32],
        adapter_version: 0,
    };
    const OFFER: Offer = Offer {
        key: RoundKey {
            model: MODEL,
            round: 7,
        },
        coefficients: core::num::NonZeroU32::new(2).unwrap(),
        participants: core::num::NonZeroU32::new(3).unwrap(),
        expires_at_unix_seconds: 100,
    };

    #[test]
    fn local_check_rejects_malformed_shapes_and_non_finite_values() {
        for values in [&[][..], &[1.0], &[1.0, 2.0, 3.0]] {
            assert_eq!(
                LocalUpdate::check(MODEL, 2, values).err(),
                Some(Rejection::Shape)
            );
        }
        assert_eq!(
            LocalUpdate::check(MODEL, 0, &[]).err(),
            Some(Rejection::Shape)
        );
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                LocalUpdate::check(MODEL, 2, &[1.0, invalid]).err(),
                Some(Rejection::NonFinite)
            );
        }
    }

    #[test]
    fn an_expired_offer_is_rejected_before_participation() {
        let expired = Offer {
            expires_at_unix_seconds: 0,
            ..OFFER
        };
        assert_eq!(
            AcceptedRound::accept(MODEL, 2, expired, 0),
            Err(Rejection::Expired)
        );
        assert_eq!(
            AcceptedRound::accept(MODEL, 2, OFFER, 100),
            Err(Rejection::Expired)
        );
    }

    #[test]
    fn an_offer_with_the_wrong_local_size_is_rejected_before_participation() {
        let short = Offer {
            coefficients: 1_u32.try_into().unwrap(),
            ..OFFER
        };
        assert_eq!(
            AcceptedRound::accept(MODEL, 2, short, 99),
            Err(Rejection::Shape)
        );
    }

    #[test]
    fn reloaded_factor_must_match_the_accepted_offer_at_the_time_of_use() {
        let round = AcceptedRound::accept(MODEL, 2, OFFER, 98).unwrap();
        let update = || LocalUpdate::check(MODEL, 2, &[0.5, -0.25]).unwrap();
        let pending = round.prepare(OFFER, update(), 99).unwrap();
        assert_eq!(pending.offer(), OFFER);
        assert_eq!(pending.coefficients(), &[0.5, -0.25]);
        assert_eq!(
            round.prepare(OFFER, update(), 100).err(),
            Some(Rejection::Expired)
        );
        let wrong = LocalUpdate::check(
            ModelKey {
                base: [7; 32],
                ..MODEL
            },
            2,
            &[1.0, 2.0],
        )
        .unwrap();
        assert_eq!(
            round.prepare(OFFER, wrong, 99).err(),
            Some(Rejection::Scope)
        );
        let wrong = LocalUpdate::check(MODEL, 1, &[1.0]).unwrap();
        assert_eq!(
            round.prepare(OFFER, wrong, 99).err(),
            Some(Rejection::Shape)
        );
        for changed in [
            Offer {
                key: RoundKey {
                    round: 8,
                    ..OFFER.key
                },
                ..OFFER
            },
            Offer {
                participants: 4_u32.try_into().unwrap(),
                ..OFFER
            },
            Offer {
                expires_at_unix_seconds: 101,
                ..OFFER
            },
        ] {
            assert_eq!(
                round.prepare(changed, update(), 99).err(),
                Some(Rejection::Scope)
            );
        }
    }

    #[test]
    fn matching_offer_binds_updates_to_the_offered_round() {
        assert_eq!(
            AcceptedRound::accept(MODEL, 2, OFFER, 99)
                .unwrap()
                .update_scope(),
            OFFER.key
        );
    }

    #[test]
    fn rejects_different_frozen_weights_adapter_layout_and_installed_version() {
        for installed in [
            ModelKey {
                base: [3; 32],
                ..MODEL
            },
            ModelKey {
                adapter_layout: [4; 32],
                ..MODEL
            },
            ModelKey {
                adapter_version: 6,
                ..MODEL
            },
        ] {
            assert_eq!(
                AcceptedRound::accept(installed, 2, OFFER, 99),
                Err(Rejection::Scope)
            );
        }
    }
}
