#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::{RECOVERY_SLOT_COUNT, RecoveryCodeError, RecoverySlot};

#[test]
fn recovery_slot_bounds_and_labels() {
    let all: Vec<RecoverySlot> = RecoverySlot::all().collect();
    assert_eq!(all.len(), RECOVERY_SLOT_COUNT);
    for (i, slot) in all.iter().enumerate() {
        assert_eq!(usize::from(slot.index()), i);
        assert_eq!(RecoverySlot::new(u8::try_from(i).unwrap()), Ok(*slot));
        assert_eq!(slot.label(), format!("Code {} of 10", i + 1));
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
