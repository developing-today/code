#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::{RECOVERY_CODE_LEN, RecoveryCode, RecoveryCodeError};

#[test]
fn parse_rejects_disallowed_characters_with_one_based_position() {
    // 'U' is excluded from Crockford base32; position counts separators too.
    let err = RecoveryCode::parse("0000-00U0-0000-0000-0000").unwrap_err();
    assert_eq!(err, RecoveryCodeError::InvalidCharacter { position: 8 });
    assert!(!format!("{err}").contains('U'));

    let err_bang = RecoveryCode::parse("!0000000000000000000").unwrap_err();
    assert_eq!(
        err_bang,
        RecoveryCodeError::InvalidCharacter { position: 1 }
    );
}

#[test]
fn parse_rejects_wrong_length_after_stripping_separators() {
    assert_eq!(
        RecoveryCode::parse("   ---  "),
        Err(RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 0,
        })
    );
    assert_eq!(
        RecoveryCode::parse("0000-0000-0000"),
        Err(RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 12,
        })
    );
    assert_eq!(
        RecoveryCode::parse("000000000000000000001"),
        Err(RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 21,
        })
    );
}
