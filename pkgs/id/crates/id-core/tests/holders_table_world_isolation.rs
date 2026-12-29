#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use id_core::holders::{HeldRanges, ProviderTable};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn global_and_named_worlds_are_isolated() {
    let table = ProviderTable::new();
    let hash = Hash::from([3u8; 32]);
    let n1 = node(1);
    let n2 = node(2);
    let now = Instant::now();

    table.record(None, hash, n1, HeldRanges::Complete, now);
    table.record(
        Some("public:alpha".to_owned()),
        hash,
        n2,
        HeldRanges::Unknown,
        now,
    );

    assert_eq!(table.holders(None, &hash).len(), 1);
    assert_eq!(table.holders(None, &hash)[0].endpoint, n1);
    assert_eq!(table.holders(Some("public:alpha"), &hash).len(), 1);
    assert_eq!(table.holders(Some("public:alpha"), &hash)[0].endpoint, n2);
    assert!(table.holders(Some("public:beta"), &hash).is_empty());
    assert_eq!(table.hash_count(None), 1);
    assert_eq!(table.hash_count(Some("public:alpha")), 1);
    assert_eq!(table.hash_count(Some("public:beta")), 0);
}
