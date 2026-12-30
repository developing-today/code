//! Integration oracle verifying that `RecoveryCommitment::of_public_key`
//! on `RecoverySeed::public_key` equals `RecoverySeed::commitment`.
//!
//! ABI drift audit (2026-12-26): pure Rust deterministic recovery-code
//! commitment test with no FFI exports or Roc platform ABI surface
//! (verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RecoveryCommitment, RecoverySeed, RecoverySlot};

#[test]
fn public_key_commitment_matches_direct_seed_commitment() {
    let identity = [0x88_u8; 32];
    let slot = RecoverySlot::new(7).expect("slot 7");
    let seed = RecoverySeed::from_entropy([0x63_u8; 13]);

    let pk = seed.public_key(&identity, slot);
    let from_pk = RecoveryCommitment::of_public_key(&pk);
    assert_eq!(from_pk, seed.commitment(&identity, slot));
}
