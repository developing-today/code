//! Integration tests pinning `id_core::graph::cross_signing::LinkChallenge::new`
//! same-key rejection and purpose/nonce length boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cross_signing::{
    LinkChallenge, LinkError, MAX_NONCE_BYTES, MAX_PURPOSE_BYTES,
};
use id_core::graph::delegation::Scope;

fn empty_scope() -> Scope {
    Scope::new(vec![vec![]]).unwrap()
}

#[test]
fn same_key_and_empty_or_oversized_fields_are_rejected() {
    let a = [1u8; 32];
    let b = [2u8; 32];

    assert_eq!(
        LinkChallenge::new(a, a, "same-owner", empty_scope(), vec![1], 100),
        Err(LinkError::SameKey)
    );
    assert!(matches!(
        LinkChallenge::new(a, b, "", empty_scope(), vec![1], 100),
        Err(LinkError::Malformed(_))
    ));
    let long_purpose = "p".repeat(MAX_PURPOSE_BYTES + 1);
    assert!(matches!(
        LinkChallenge::new(a, b, &long_purpose, empty_scope(), vec![1], 100),
        Err(LinkError::Malformed(_))
    ));
    assert!(matches!(
        LinkChallenge::new(a, b, "ok", empty_scope(), vec![], 100),
        Err(LinkError::Malformed(_))
    ));
    assert!(matches!(
        LinkChallenge::new(a, b, "ok", empty_scope(), vec![7; MAX_NONCE_BYTES + 1], 100),
        Err(LinkError::Malformed(_))
    ));
}

#[test]
fn exact_max_purpose_and_nonce_lengths_are_accepted() {
    let max_purpose = "p".repeat(MAX_PURPOSE_BYTES);
    let max_nonce = vec![0x5a; MAX_NONCE_BYTES];
    let c = LinkChallenge::new([1; 32], [2; 32], &max_purpose, empty_scope(), max_nonce, 42)
        .unwrap();
    assert_eq!(c.purpose.len(), MAX_PURPOSE_BYTES);
    assert_eq!(c.nonce.len(), MAX_NONCE_BYTES);
}
