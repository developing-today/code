//! Integration oracle verifying that `RecoveryCode::parse` rejects `'U'` and
//! punctuation with `InvalidCharacter { position }` without echoing the char.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RecoveryCode, RecoveryCodeError};

#[test]
fn disallowed_characters_fail_with_one_based_position_only() {
    let err_u = RecoveryCode::parse("0123-4567-89AB-CDEF-GHJU")
        .expect_err("U is excluded from Crockford base32");
    assert_eq!(err_u, RecoveryCodeError::InvalidCharacter { position: 24 });
    assert!(!err_u.to_string().contains('U'));

    let err_sym = RecoveryCode::parse("01_3456789ABCDEFGHJK")
        .expect_err("underscore must fail");
    assert_eq!(err_sym, RecoveryCodeError::InvalidCharacter { position: 3 });
}
