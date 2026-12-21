//! Shared identity for federated `LoRA` rounds.

#![no_std]
#![forbid(unsafe_code)]

/// SHA-256 digests of the frozen base weights and the adapter tensor layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelKey {
    pub base: [u8; 32],
    pub adapter_layout: [u8; 32],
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
}
