#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::identity::{
    IDENTITY_KIND, age_lower_bound_ms, display_identity, is_identity_kind, pseudonym,
    resolve_subject,
};

#[test]
fn identity_kind_matches_constant_only() {
    assert!(is_identity_kind(IDENTITY_KIND));
    assert!(!is_identity_kind("chat.message.v1"));
}

#[test]
fn pseudonym_is_deterministic_and_distinct_per_author() {
    let a = [1u8; 32];
    let b = [2u8; 32];
    let pa = pseudonym(&a);
    let pb = pseudonym(&b);
    assert_eq!(pa, pseudonym(&a));
    assert!(!pa.is_empty());
    assert_ne!(pa, pb);
}

#[test]
fn display_identity_prefers_non_empty_name_and_falls_back_to_pseudonym() {
    let author = [3u8; 32];
    let fallback = pseudonym(&author);
    assert_eq!(display_identity(&author, None), fallback);
    assert_eq!(display_identity(&author, Some("   ")), fallback);
    assert_eq!(display_identity(&author, Some("Alice")), "Alice");
}

#[test]
fn age_lower_bound_and_empty_subject_resolution() {
    assert_eq!(age_lower_bound_ms(None, 5_000), None);
    assert_eq!(age_lower_bound_ms(Some(1_000), 5_000), Some(4_000));
    assert_eq!(age_lower_bound_ms(Some(6_000), 5_000), Some(0));
    assert_eq!(resolve_subject(std::iter::empty(), &[4u8; 32]), None);
}
