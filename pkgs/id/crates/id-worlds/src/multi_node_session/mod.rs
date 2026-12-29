//! Multi-node cross-host world sessions (`#20629`).
//!
//! # Architectural Invariant — Strictly Per-World Session Authority
//!
//! There is **no central session coordinator** in `id`. Each world validates
//! its own join capabilities and F12.11 resume tokens independently
//! (`session_authority_is_per_world_with_no_coordinator`).
//!
//! This module implements the cross-host world-admission trust and
//! attestation contract plus multi-node session wiring:
//!
//! - [`trust`]: signed [`HostAttestation`]s (torsion-free canonical Ed25519
//!   with unique domain tag `b"developing-today/id/cross-host-attestation/v1\0"`),
//!   [`CrossHostTrustPolicy`], [`CrossHostTrustStore`] (pinned hosts, TTL &
//!   clock-skew bounds, per-`(host_key, world_id)` monotonic epoch checks, and
//!   per-route monotonic nonce replay protection), and signed
//!   [`CrossWorldFrame`]s.
//! - [`router`]: [`MultiNodeSessionRouter`] managing independent per-world
//!   [`ParticipantWorldLink`]s, refusing cross-world capability or resume-token
//!   reuse, enforcing [`crate::multi_transport::AsymmetricRoutePolicy`]
//!   non-downgrade, and preserving sibling worlds across single-world drop and
//!   F12.11 resume.

pub mod router;
pub mod trust;

pub use router::{
    DeliveredCrossWorldEffect, MultiNodeSessionError, MultiNodeSessionRouter, ParticipantWorldLink,
    WorldAuthorityRecord,
};
pub use trust::{
    CROSS_WORLD_FRAME_DOMAIN, CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore,
    CrossWorldFrame, HOST_ATTESTATION_DOMAIN, HostAttestation,
};

#[cfg(test)]
mod tests;
