#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::petname::normalize_name;

#[test]
fn normalize_name_enforces_trim_length_control_and_format_rules() {
    assert_eq!(normalize_name("  Alice  ").unwrap(), "Alice");
    let max_ok = "a".repeat(64);
    assert_eq!(normalize_name(&max_ok).unwrap(), max_ok);

    assert!(normalize_name("").is_err());
    assert!(normalize_name("   \t ").is_err());
    assert!(normalize_name(&"a".repeat(65)).is_err());
    assert!(normalize_name("Ali\nce").is_err());
    assert!(normalize_name("Ali\0ce").is_err());
    assert!(normalize_name("Ali\u{200B}ce").is_err());
    assert!(normalize_name("Ali\u{202E}ce").is_err());
}
