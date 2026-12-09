#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::directory::{hex_to_array, normalize_email, normalize_key};

#[test]
fn normalize_key_and_hex_to_array() {
    let upper = "AB".repeat(32);
    let lower = "ab".repeat(32);
    assert_eq!(normalize_key(&upper).unwrap(), lower);
    assert_eq!(normalize_key(&format!("  {upper}  ")).unwrap(), lower);
    assert!(normalize_key("abcd").is_err());
    assert!(normalize_key(&"zz".repeat(32)).is_err());

    assert_eq!(hex_to_array::<4>("deadbeef"), Some([0xde, 0xad, 0xbe, 0xef]));
    assert_eq!(hex_to_array::<4>("dead"), None);
    assert_eq!(hex_to_array::<4>("nothex!!"), None);
}

#[test]
fn normalize_email_folds_case_and_rejects_invalid() {
    assert_eq!(
        normalize_email("  Alice@Example.COM  ").unwrap(),
        "alice@example.com"
    );
    assert!(normalize_email("").is_err());
    assert!(normalize_email("no-at-sign").is_err());
    assert!(normalize_email("@missing-local.com").is_err());
    assert!(normalize_email("missing-domain@").is_err());
}
