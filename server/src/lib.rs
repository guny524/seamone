//! Coordinator-side identity check for a single federated round.

#![forbid(unsafe_code)]

pub mod cohort;
pub mod inbox;
pub mod release;
pub mod secure_sum;
mod storage;

use seamone_fl_contract::RoundKey;

/// Scope assigned by the coordinator before collecting contributions.
pub struct RoundScope(RoundKey);

impl RoundScope {
    #[must_use]
    pub const fn new(key: RoundKey) -> Self {
        Self(key)
    }

    /// Checks the scope before a contribution can reach aggregation.
    #[must_use]
    pub fn matches(&self, update_scope: RoundKey) -> bool {
        self.0 == update_scope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seamone_fl_contract::ModelKey;

    #[test]
    fn rejects_stale_rounds_and_updates_for_other_layouts_or_versions() {
        let key = RoundKey {
            model: ModelKey {
                base: [1; 32],
                adapter_layout: [2; 32],
                adapter_version: 0,
            },
            round: 7,
        };
        let scope = RoundScope::new(key);
        assert!(scope.matches(key));
        assert!(!scope.matches(RoundKey { round: 6, ..key }));
        assert!(!scope.matches(RoundKey {
            model: ModelKey {
                base: [3; 32],
                ..key.model
            },
            ..key
        }));
        assert!(!scope.matches(RoundKey {
            model: ModelKey {
                adapter_layout: [4; 32],
                ..key.model
            },
            ..key
        }));
        assert!(!scope.matches(RoundKey {
            model: ModelKey {
                adapter_version: 6,
                ..key.model
            },
            ..key
        }));
    }
}
