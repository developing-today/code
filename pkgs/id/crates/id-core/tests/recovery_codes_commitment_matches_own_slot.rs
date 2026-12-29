//! Integration oracle verifying that a derived `RecoveryCode` opens its own
//! `(identity_id_raw, slot)` commitment.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RecoverySeed, RecoverySlot};

#[test]
fn code_matches_commitment_for_same_identity_and_slot() {
    let identity = [0x31_u8; 32];
    let slot = RecoverySlot::new(3).expect("valid slot");
    let seed = RecoverySeed::from_entropy([0x55_u8; 13]);
    let commitment = seed.commitment(&identity, slot);
    let code = seed.to_code();

    assert!(code.matches(&identity, slot, &commitment));
}
