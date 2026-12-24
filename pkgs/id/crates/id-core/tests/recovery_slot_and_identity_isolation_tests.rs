#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::{RecoverySeed, RecoverySlot};

#[test]
fn same_seed_derives_distinct_keys_across_slots_and_identities() {
    let id_a = [1u8; 32];
    let id_b = [2u8; 32];
    let seed = RecoverySeed::from_entropy([0x5au8; 13]);
    let code = seed.to_code();
    let s0 = RecoverySlot::new(0).unwrap();
    let s1 = RecoverySlot::new(1).unwrap();

    let c_a0 = seed.commitment(&id_a, s0);
    let c_a1 = seed.commitment(&id_a, s1);
    let c_b0 = seed.commitment(&id_b, s0);

    assert_ne!(c_a0, c_a1);
    assert_ne!(c_a0, c_b0);
    assert_ne!(c_a1, c_b0);

    assert!(code.matches(&id_a, s0, &c_a0));
    assert!(!code.matches(&id_a, s1, &c_a0));
    assert!(!code.matches(&id_b, s0, &c_a0));
}
