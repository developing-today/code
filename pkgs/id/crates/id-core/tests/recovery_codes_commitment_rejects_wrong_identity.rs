//! Integration oracle verifying identity binding: a code committed for
//! identity A does not match under identity B.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RecoverySeed, RecoverySlot};

#[test]
fn code_for_identity_a_does_not_open_commitment_under_identity_b() {
    let id_a = [0xaa_u8; 32];
    let id_b = [0xbb_u8; 32];
    let slot = RecoverySlot::new(4).expect("slot 4");
    let seed = RecoverySeed::from_entropy([0x99_u8; 13]);
    let commit_a = seed.commitment(&id_a, slot);
    let code = seed.to_code();

    assert!(code.matches(&id_a, slot, &commit_a));
    assert!(!code.matches(&id_b, slot, &commit_a));
}
