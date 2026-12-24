#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::access::{ALLOWED_NODES_FILE, AccessPolicy, load_allowed_nodes, parse_allowed_nodes};
use iroh::SecretKey;

fn key_id(seed: u8) -> iroh::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn open_policy_allows_any_writer_and_reports_open() {
    let policy = AccessPolicy::open();
    assert!(policy.is_open());
    assert!(policy.can_write(&key_id(1)));
    assert!(policy.can_write(&key_id(2)));
    assert_eq!(policy.writers(), [] as [iroh::PublicKey; 0]);
}

#[test]
fn restricted_policy_enforces_writers_and_allows_runtime_addition() {
    let a = key_id(10);
    let b = key_id(11);
    let c = key_id(12);

    let policy = AccessPolicy::restricted([a]);
    assert!(!policy.is_open());
    assert!(policy.can_write(&a));
    assert!(!policy.can_write(&b));

    policy.allow(b);
    assert!(policy.can_write(&b));
    assert!(!policy.can_write(&c));
    assert_eq!(policy.writers().len(), 2);
}

#[test]
fn parse_and_load_allowed_nodes_ignores_comments_and_invalid_lines() {
    let a = key_id(21);
    let b = key_id(22);
    let text = format!("# allowed writers\n\n{a}\nnot-a-valid-node-id\n  {b}  \n");

    let parsed = parse_allowed_nodes(&text);
    assert_eq!(parsed, vec![a, b]);

    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load_allowed_nodes(dir.path()), [] as [iroh::PublicKey; 0]);

    std::fs::write(dir.path().join(ALLOWED_NODES_FILE), &text).unwrap();
    assert_eq!(load_allowed_nodes(dir.path()), vec![a, b]);
}
