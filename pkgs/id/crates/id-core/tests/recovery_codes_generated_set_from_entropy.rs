#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SLOT_COUNT, RecoverySlot};

#[test]
fn generated_recovery_codes_binds_all_ten_slots_and_commitments() {
    let identity = [0x99u8; 32];
    let set = GeneratedRecoveryCodes::from_entropy(&identity, |slot| {
        [slot.index().wrapping_add(10); 13]
    });

    assert_eq!(set.commitments().len(), RECOVERY_SLOT_COUNT);
    for slot in RecoverySlot::all() {
        let code = set.code(slot);
        let comm = &set.commitments()[usize::from(slot.index())];
        assert!(code.matches(&identity, slot, comm));
        for other in RecoverySlot::all() {
            if other != slot {
                assert!(!code.matches(&identity, other, comm));
            }
        }
    }

    let fresh = GeneratedRecoveryCodes::generate(&identity);
    let unique_codes: BTreeSet<String> = RecoverySlot::all()
        .map(|s| fresh.code(s).canonical().to_owned())
        .collect();
    assert_eq!(unique_codes.len(), RECOVERY_SLOT_COUNT);
}
