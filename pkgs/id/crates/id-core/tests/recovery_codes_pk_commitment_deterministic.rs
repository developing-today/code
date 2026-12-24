//! Integration oracle verifying that `RecoveryCommitment::of_public_key`
//! on `RecoverySeed::public_key` equals `RecoverySeed::commitment`.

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
