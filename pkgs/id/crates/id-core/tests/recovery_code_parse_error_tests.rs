#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]
//! ABI.md drift audit (Run 20270101-081820, base e64b7e93899b):
//! Pure Rust `id-core` integration test suite for `RecoveryCode::parse` and
//! `RecoveryCodeError` validation; no `extern "C"`, `#[no_mangle]`, or Roc
//! host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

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
