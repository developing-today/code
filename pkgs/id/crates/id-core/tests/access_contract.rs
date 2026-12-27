#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::access::{ALLOWED_NODES_FILE, AccessPolicy, parse_allowed_nodes};
use iroh_base::SecretKey;

#[test]
fn access_policy_open_restricted_and_dynamic_allow() {
    assert_eq!(ALLOWED_NODES_FILE, ".iroh-allowed");

    let a = SecretKey::from_bytes(&[1u8; 32]).public();
    let b = SecretKey::from_bytes(&[2u8; 32]).public();

    let open = AccessPolicy::open();
    assert!(open.is_open());
    assert!(open.can_write(&a));
    assert!(open.can_write(&b));

    let restricted = AccessPolicy::restricted([a]);
    assert!(!restricted.is_open());
    assert!(restricted.can_write(&a));
    assert!(!restricted.can_write(&b));
    assert_eq!(restricted.writers().len(), 1);

    restricted.allow(b);
    assert!(restricted.can_write(&b));
    assert_eq!(restricted.writers().len(), 2);
}

#[test]
fn parse_allowed_nodes_ignores_comments_and_blank_lines() {
    let a = SecretKey::from_bytes(&[3u8; 32]).public();
    let text = format!("# comment\n\n  {a}  \nnot-a-valid-key\n");
    let parsed = parse_allowed_nodes(&text);
    assert_eq!(parsed, vec![a]);
}
