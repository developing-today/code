#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::assertion_vocabulary` (Refs #10192).

use id_render::assertion_vocabulary::{
    ASSERTION_VOCABULARY_VERSION, DIMENSIONS, SPACING_TOKENS, lookup_dimension, parse_assert_slot,
};

#[test]
fn assertion_vocabulary_exports_version_dimensions_and_spacing() {
    assert_eq!(ASSERTION_VOCABULARY_VERSION, "1");
    assert!(!DIMENSIONS.is_empty());
    assert_eq!(SPACING_TOKENS.len(), 9);
    let tone = lookup_dimension("tone").expect("tone dimension exists");
    assert!(tone.tokens.contains(&"surface-base"));
    assert!(lookup_dimension("nonexistent-dim").is_none());
}

#[test]
fn parse_assert_slot_accepts_valid_pairs() {
    let parsed = parse_assert_slot("tone surface-base, pad space-4").expect("valid slot");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].dimension, "tone");
    assert_eq!(parsed[0].token, "surface-base");
    assert_eq!(parsed[1].dimension, "pad");
    assert_eq!(parsed[1].token, "space-4");
}

#[test]
fn parse_assert_slot_rejects_duplicate_dimensions_and_raw_values() {
    let dup = parse_assert_slot("tone surface-base, tone surface-raised");
    assert!(dup.is_err());

    let raw = parse_assert_slot("tone #ff0000");
    assert!(raw.is_err());

    let unknown = parse_assert_slot("madeup token");
    assert!(unknown.is_err());
}
