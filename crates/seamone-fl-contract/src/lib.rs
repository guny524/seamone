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
