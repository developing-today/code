//! Integration oracle verifying `RecoverySlot::new`, `all`, and `label`
//! against `RECOVERY_SLOT_COUNT == 10`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RECOVERY_SLOT_COUNT, RecoveryCodeError, RecoverySlot};

#[test]
fn recovery_slot_accepts_zero_through_nine_and_rejects_out_of_range() {
    assert_eq!(RECOVERY_SLOT_COUNT, 10);
    let slots: Vec<RecoverySlot> = RecoverySlot::all().collect();
    assert_eq!(slots.len(), 10);
    for (idx, slot) in slots.iter().enumerate() {
        assert_eq!(usize::from(slot.index()), idx);
        assert_eq!(RecoverySlot::new(slot.index()), Ok(*slot));
        assert_eq!(slot.label(), format!("Code {} of 10", idx + 1));
    }
    assert_eq!(
        RecoverySlot::new(10),
        Err(RecoveryCodeError::SlotOutOfRange(10))
    );
    assert_eq!(
        RecoverySlot::new(255),
        Err(RecoveryCodeError::SlotOutOfRange(255))
    );
}
