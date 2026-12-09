#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::identity::{
    IDENTITY_KIND, age_lower_bound_ms, display_identity, is_identity_kind, pseudonym,
};

#[test]
fn identity_kind_and_pseudonym_formatting() {
    assert_eq!(IDENTITY_KIND, "identity");
    assert!(is_identity_kind(IDENTITY_KIND));
    assert!(!is_identity_kind("other"));

    let mut author = [0u8; 32];
    author[0] = 0xab;
    author[1] = 0xcd;
    author[2] = 0xef;
    author[3] = 0x01;
    author[4] = 0x23;
    assert_eq!(pseudonym(&author), "user-abcdef0123");
}

#[test]
fn display_identity_and_age_lower_bound_behave_deterministically() {
    let author = [0x11u8; 32];
    assert_eq!(display_identity(&author, Some("Alice")), "Alice");
    assert_eq!(display_identity(&author, Some("")), pseudonym(&author));
    assert_eq!(display_identity(&author, None), pseudonym(&author));

    assert_eq!(age_lower_bound_ms(None, 5_000), None);
    assert_eq!(age_lower_bound_ms(Some(1_000), 5_000), Some(4_000));
    assert_eq!(age_lower_bound_ms(Some(6_000), 5_000), Some(0));
}
