//! Integration oracle verifying that `Debug` formatting on `RecoverySeed`
//! and `RecoveryCode` is redacted and never leaks canonical code characters.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::RecoverySeed;

#[test]
fn debug_output_is_redacted_for_seed_and_code() {
    let seed = RecoverySeed::from_entropy([0x12_u8; 13]);
    let code = seed.to_code();
    let seed_dbg = format!("{seed:?}");
    let code_dbg = format!("{code:?}");

    assert_eq!(seed_dbg, "RecoverySeed(<redacted>)");
    assert_eq!(code_dbg, "RecoveryCode(<redacted>)");
    assert!(!code_dbg.contains(code.canonical()));
}
