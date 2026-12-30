//! Selects federated rounds compatible with a device's installed model and adapter.

#![no_std]
#![forbid(unsafe_code)]

use seamone_fl_contract::{ModelKey, RoundKey};

/// A round whose model and adapter layout match the installed artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceptedRound(RoundKey);

impl AcceptedRound {
    /// Accepts an offer from the coordinator when the installed model matches.
    #[must_use]
    pub fn accept(installed: ModelKey, offer: RoundKey) -> Option<Self> {
        (installed == offer.model).then_some(Self(offer))
    }

    /// Identifies the round that a later local update belongs to.
    #[must_use]
    pub const fn update_scope(self) -> RoundKey {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: ModelKey = ModelKey {
        base: [1; 32],
        adapter_layout: [2; 32],
    };
    const OFFER: RoundKey = RoundKey {
        model: MODEL,
        round: 7,
    };

    #[test]
    fn matching_offer_binds_updates_to_the_offered_round() {
        assert_eq!(
            AcceptedRound::accept(MODEL, OFFER).unwrap().update_scope(),
            OFFER
        );
    }

    #[test]
    fn rejects_different_frozen_weights_and_different_adapter_layout() {
        for installed in [
            ModelKey {
                base: [3; 32],
                ..MODEL
            },
            ModelKey {
                adapter_layout: [4; 32],
                ..MODEL
            },
        ] {
            assert!(AcceptedRound::accept(installed, OFFER).is_none());
        }
    }
}
