#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use id_core::holders::{HeldRanges, ProviderTable};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn cloned_provider_table_shares_backing_state_and_counts() {
    let table = ProviderTable::default();
    let clone = table.clone();
    assert!(table.is_empty());
    assert_eq!(clone.len(), 0);

    let now = Instant::now();
    let hash = Hash::from([8u8; 32]);
    table.record(
        Some("public".to_owned()),
        hash,
        node(1),
        HeldRanges::Complete,
        now,
    );
    clone.record(
        Some("public".to_owned()),
        hash,
        node(2),
        HeldRanges::Unknown,
        now,
    );

    assert!(!table.is_empty());
    assert_eq!(table.len(), 2);
    assert_eq!(clone.len(), 2);
    assert_eq!(table.hash_count(Some("public")), 1);
    assert_eq!(clone.holders(Some("public"), &hash).len(), 2);
}
