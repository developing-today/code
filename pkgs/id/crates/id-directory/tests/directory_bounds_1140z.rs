//! Integration tests for `id_directory::directory` validation boundaries (`#8591`).
//!
//! Verifies `normalize_email` length/dot/label guards, `normalize_key` Ed25519
//! point verification, and `hex_to_array` fixed-width decoding.

use ed25519_dalek::SigningKey;
use id_directory::directory::{hex_to_array, normalize_email, normalize_key};

#[test]
fn normalize_email_enforces_length_dot_and_label_boundaries() {
    assert_eq!(
        normalize_email("  Ops.Team+alerts@Sub-Domain.Example.ORG  ")
            .ok()
            .as_deref(),
        Some("ops.team+alerts@sub-domain.example.org")
    );

    // Leading, trailing, or consecutive dots in local part are rejected.
    assert!(normalize_email(".alice@example.com").is_err());
    assert!(normalize_email("alice.@example.com").is_err());
    assert!(normalize_email("a..b@example.com").is_err());

    // Domain labels reject leading/trailing hyphens and missing TLD dot.
    assert!(normalize_email("alice@localhost").is_err());
    assert!(normalize_email("alice@-bad.example.com").is_err());
    assert!(normalize_email("alice@bad-.example.com").is_err());
    assert!(normalize_email("alice@sub..example.com").is_err());

    // Local part > 64 chars and domain label > 63 chars are rejected.
    let long_local = format!("{}@example.com", "a".repeat(65));
    assert!(normalize_email(&long_local).is_err());

    let long_label = format!("a@{}.com", "b".repeat(64));
    assert!(normalize_email(&long_label).is_err());

    // Total length > 254 chars is rejected even with valid-sized labels.
    let over_254 = format!(
        "{}@{}.{}.{}.{}.com",
        "a".repeat(60),
        "b".repeat(50),
        "c".repeat(50),
        "d".repeat(50),
        "e".repeat(50)
    );
    assert!(over_254.len() > 254);
    assert!(normalize_email(&over_254).is_err());
}

#[test]
fn normalize_key_validates_ed25519_points_and_folds_case() {
    let signing = SigningKey::from_bytes(&[0x42u8; 32]);
    let lower: String = signing
        .verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let upper = lower.to_ascii_uppercase();

    assert_eq!(
        normalize_key(&format!(
            "  {upper}
"
        ))
        .ok()
        .as_deref(),
        Some(lower.as_str())
    );
    assert!(normalize_key("").is_err());
    assert!(normalize_key("deadbeef").is_err());
    assert!(normalize_key(&"gg".repeat(32)).is_err());
}

#[test]
fn hex_to_array_enforces_exact_length_and_hex_digits() {
    assert_eq!(hex_to_array::<2>("00ff"), Some([0x00, 0xff]));
    assert_eq!(hex_to_array::<2>("00FF"), Some([0x00, 0xff]));
    assert_eq!(hex_to_array::<2>("00"), None);
    assert_eq!(hex_to_array::<2>("00ff00"), None);
    assert_eq!(hex_to_array::<2>("00zz"), None);
}
