#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::petname::{fold, is_format_char};

#[test]
fn fold_lowercases_and_strips_unicode_format_chars() {
    assert!(is_format_char('\u{200B}'));
    assert!(is_format_char('\u{202E}'));
    assert!(is_format_char('\u{FEFF}'));
    assert!(!is_format_char('a'));

    assert_eq!(fold("Alice"), "alice");
    assert_eq!(fold("A\u{200B}li\u{202E}ce"), "alice");
    assert_eq!(fold("ÜBER"), "über");
}
