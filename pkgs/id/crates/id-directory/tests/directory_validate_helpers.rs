#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_directory::directory::{hex_to_array, normalize_email, normalize_key};

#[test]
fn normalize_key_and_hex_to_array() {
    // A real Ed25519 public key: normalize_key validates the point via
    // VerifyingKey::from_bytes (directory/validate.rs), so a repeated-byte
    // hex pattern like "AB"*32 (not a valid Edwards point) is rejected.
    let signing = SigningKey::from_bytes(&[7u8; 32]);
    let lower: String = signing
        .verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let upper = lower.to_uppercase();
    assert_eq!(normalize_key(&upper).unwrap(), lower);
    assert_eq!(normalize_key(&format!("  {upper}  ")).unwrap(), lower);
    assert!(normalize_key("abcd").is_err());
    assert!(normalize_key(&"zz".repeat(32)).is_err());

    assert_eq!(
        hex_to_array::<4>("deadbeef"),
        Some([0xde, 0xad, 0xbe, 0xef])
    );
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
