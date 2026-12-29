//! Integration oracle verifying that `GeneratedRecoveryCodes::from_entropy`
//! yields 10 slot commitments where each code opens only its own slot.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SLOT_COUNT, RecoverySlot};

#[test]
fn generated_recovery_set_binds_each_code_to_its_own_slot_only() {
    let identity = [0x44_u8; 32];
    let set = GeneratedRecoveryCodes::from_entropy(&identity, |slot| [slot.index() + 1; 13]);
    let commitments = set.commitments();
    assert_eq!(commitments.len(), RECOVERY_SLOT_COUNT);

    for slot in RecoverySlot::all() {
        let code = set.code(slot);
        for target in RecoverySlot::all() {
            let expected = slot == target;
            assert_eq!(
                code.matches(&identity, target, &commitments[usize::from(target.index())]),
                expected
            );
        }
    }
}
