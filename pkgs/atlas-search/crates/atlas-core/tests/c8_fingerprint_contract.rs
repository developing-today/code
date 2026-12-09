//! Contract tests for `atlas_core::c8_fingerprint`.

use atlas_core::c8_fingerprint::{
    normalize_error_string, ErrorFingerprint, C8_FINGERPRINT_SCHEMA_VERSION, FINGERPRINT_ALGORITHM,
};

#[test]
fn fingerprint_constants_and_determinism() {
    assert_eq!(C8_FINGERPRINT_SCHEMA_VERSION, 1);
    assert_eq!(FINGERPRINT_ALGORITHM, "sha256");

    let fp1 = ErrorFingerprint::of("connection refused on port 5432");
    let fp2 = ErrorFingerprint::of("connection refused on port 5432");
    assert_eq!(fp1, fp2);
    assert!(fp1.id().starts_with("sha256:"));
}

#[test]
fn normalize_error_string_is_idempotent() {
    let raw = "  ERROR: timeout after 30s  ";
    let once = normalize_error_string(raw);
    let twice = normalize_error_string(&once);
    assert_eq!(once, twice);
    assert!(!once.is_empty());
}
