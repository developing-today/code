//! Integration oracle verifying slot domain separation: a code committed on
//! slot 0 does not match when checked against slot 1.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RecoverySeed, RecoverySlot};

#[test]
fn code_from_slot_zero_does_not_open_slot_one_commitment() {
    let identity = [0x77_u8; 32];
    let slot0 = RecoverySlot::new(0).expect("slot 0");
    let slot1 = RecoverySlot::new(1).expect("slot 1");
    let seed = RecoverySeed::from_entropy([0x24_u8; 13]);
    let commit0 = seed.commitment(&identity, slot0);
    let code = seed.to_code();

    assert!(code.matches(&identity, slot0, &commit0));
    assert!(!code.matches(&identity, slot1, &commit0));
}
