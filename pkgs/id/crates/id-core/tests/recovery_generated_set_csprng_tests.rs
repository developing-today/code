#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::BTreeSet;
use id_core::recovery_codes::{
    GeneratedRecoveryCodes, RECOVERY_CODE_LEN, RECOVERY_SLOT_COUNT, RecoverySeed, RecoverySlot,
};

#[test]
fn csprng_generated_set_produces_ten_unique_valid_codes() {
    let id = [0x99u8; 32];
    let set = GeneratedRecoveryCodes::generate(&id);

    let mut canonicals = BTreeSet::new();
    let mut commits = BTreeSet::new();
    for slot in RecoverySlot::all() {
        let code = set.code(slot);
        assert_eq!(code.canonical().len(), RECOVERY_CODE_LEN);
        assert_eq!(code.printed().len(), RECOVERY_CODE_LEN + 4);
        assert!(canonicals.insert(code.canonical().to_string()));
        let commit = set.commitments()[usize::from(slot.index())];
        assert!(commits.insert(commit.0));
        assert!(code.matches(&id, slot, &commit));
    }
    assert_eq!(canonicals.len(), RECOVERY_SLOT_COUNT);
    assert_eq!(commits.len(), RECOVERY_SLOT_COUNT);

    let s1 = RecoverySeed::generate();
    let s2 = RecoverySeed::generate();
    assert_eq!(s1.as_bytes()[0] & 0xf0, 0);
    assert_ne!(s1.as_bytes(), s2.as_bytes());
}
