#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::{GeneratedRecoveryCodes, RecoverySlot};

#[test]
fn generated_set_from_entropy_matches_each_slot_and_redacts_debug() {
    let id = [0x77u8; 32];
    let mut seen_slots = Vec::new();
    let set = GeneratedRecoveryCodes::from_entropy(&id, |slot| {
        seen_slots.push(slot.index());
        [slot.index().wrapping_add(1); 13]
    });
    assert_eq!(seen_slots, (0u8..10).collect::<Vec<_>>());

    for slot in RecoverySlot::all() {
        let code = set.code(slot);
        let commit = &set.commitments()[usize::from(slot.index())];
        assert!(code.matches(&id, slot, commit));
        let other = RecoverySlot::new((slot.index() + 1) % 10).unwrap();
        assert!(!code.matches(&id, other, commit));
    }

    let dbg = format!("{set:?}");
    assert!(dbg.contains("<redacted>"));
    assert!(!dbg.contains(set.code(RecoverySlot::new(0).unwrap()).canonical()));
}
