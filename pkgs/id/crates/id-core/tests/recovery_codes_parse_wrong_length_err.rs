//! Integration oracle verifying that `RecoveryCode::parse` returns
//! `RecoveryCodeError::WrongLength` for inputs with != 20 base32 symbols.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RECOVERY_CODE_LEN, RecoveryCode, RecoveryCodeError};

#[test]
fn empty_short_and_long_inputs_return_wrong_length() {
    assert_eq!(
        RecoveryCode::parse("   ---  "),
        Err(RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 0,
        })
    );
    assert_eq!(
        RecoveryCode::parse("0123-4567-89AB-CDEF-GHJ"),
        Err(RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 19,
        })
    );
    assert_eq!(
        RecoveryCode::parse("0123456789ABCDEFGHJKM"),
        Err(RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 21,
        })
    );
}
