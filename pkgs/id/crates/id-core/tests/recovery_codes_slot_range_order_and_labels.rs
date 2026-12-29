#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::recovery_codes::{
    RECOVERY_CODE_LEN, RECOVERY_KEY_INFO, RECOVERY_SEED_LEN, RECOVERY_SLOT_COUNT,
    RecoveryCodeError, RecoverySlot,
};

#[test]
fn recovery_constants_and_slot_invariants() {
    assert_eq!(RECOVERY_SLOT_COUNT, 10);
    assert_eq!(RECOVERY_CODE_LEN, 20);
    assert_eq!(RECOVERY_SEED_LEN, 13);
    assert_eq!(RECOVERY_KEY_INFO, b"id-recovery-key-v1");

    let all: Vec<RecoverySlot> = RecoverySlot::all().collect();
    assert_eq!(all.len(), RECOVERY_SLOT_COUNT);
    for (i, slot) in all.iter().enumerate() {
        assert_eq!(usize::from(slot.index()), i);
        assert_eq!(RecoverySlot::new(u8::try_from(i).unwrap()).unwrap(), *slot);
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
