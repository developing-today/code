//! Integration oracle pinning `RECOVERY_KEY_INFO` and verifying that
//! `RecoveryCode::parse(&code.printed())` reproduces the exact code.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RECOVERY_KEY_INFO, RecoveryCode, RecoverySeed};

#[test]
fn key_info_prefix_is_pinned_and_printed_form_round_trips() {
    assert_eq!(RECOVERY_KEY_INFO, b"id-recovery-key-v1");
    let code = RecoverySeed::from_entropy([0x0a_u8; 13]).to_code();
    let printed = code.printed();
    let reparsed = RecoveryCode::parse(&printed).expect("reparse printed code");
    assert_eq!(reparsed, code);
}
