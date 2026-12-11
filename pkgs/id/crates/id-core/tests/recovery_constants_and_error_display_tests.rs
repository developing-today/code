#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::{
    RECOVERY_CODE_LEN, RECOVERY_KEY_INFO, RECOVERY_SEED_LEN, RECOVERY_SLOT_COUNT, RecoveryCodeError,
};

#[test]
fn constants_and_error_messages_match_contract() {
    assert_eq!(RECOVERY_SLOT_COUNT, 10);
    assert_eq!(RECOVERY_CODE_LEN, 20);
    assert_eq!(RECOVERY_SEED_LEN, 13);
    assert_eq!(RECOVERY_KEY_INFO, b"id-recovery-key-v1");

    assert_eq!(
        format!("{}", RecoveryCodeError::InvalidCharacter { position: 3 }),
        "recovery code character 3 is not allowed"
    );
    assert_eq!(
        format!(
            "{}",
            RecoveryCodeError::WrongLength {
                expected: 20,
                found: 19
            }
        ),
        "a recovery code has 20 characters, not 19"
    );
    assert_eq!(
        format!("{}", RecoveryCodeError::SlotOutOfRange(12)),
        "recovery slot 12 is out of range (0 to 9)"
    );
}
