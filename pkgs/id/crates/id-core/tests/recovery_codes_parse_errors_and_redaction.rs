#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::recovery_codes::{
    GeneratedRecoveryCodes, RECOVERY_CODE_LEN, RecoveryCode, RecoveryCodeError, RecoverySeed,
    RecoverySlot,
};

#[test]
fn parse_reports_invalid_char_position_and_wrong_length() {
    // 'U' is excluded from Crockford base32; at 1-based position 5 here.
    assert_eq!(
        RecoveryCode::parse("0123U56789ABCDEFGHJK"),
        Err(RecoveryCodeError::InvalidCharacter { position: 5 })
    );
    // Underscore is not an allowed separator.
    assert_eq!(
        RecoveryCode::parse("0123_4567-89AB-CDEF-GHJK"),
        Err(RecoveryCodeError::InvalidCharacter { position: 5 })
    );
    assert_eq!(
        RecoveryCode::parse("0123-4567"),
        Err(RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 8,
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

#[test]
fn debug_formatting_never_leaks_seed_or_code_text() {
    let seed = RecoverySeed::from_entropy([0xABu8; 13]);
    let code = seed.to_code();
    let canonical = code.canonical().to_owned();

    assert_eq!(format!("{seed:?}"), "RecoverySeed(<redacted>)");
    assert!(!format!("{code:?}").contains(&canonical));

    let set = GeneratedRecoveryCodes::from_entropy(&[7u8; 32], |slot| [slot.index() + 1; 13]);
    let debug_set = format!("{set:?}");
    for slot in RecoverySlot::all() {
        assert!(!debug_set.contains(set.code(slot).canonical()));
    }
}
