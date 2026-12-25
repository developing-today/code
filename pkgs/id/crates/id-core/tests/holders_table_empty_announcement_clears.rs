#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use id_core::holders::{HolderAnnouncement, ProviderTable};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn empty_complete_announcement_prunes_endpoint_and_emptied_world() {
    let table = ProviderTable::new();
    let n = node(35);
    let now = Instant::now();

    let initial = HolderAnnouncement::new(
        n,
        Some("public:temp".to_owned()),
        vec![Hash::from([4u8; 32]), Hash::from([5u8; 32])],
        1,
    );
    table.apply_announcement(&initial, now);
    assert_eq!(table.len(), 2);
    assert_eq!(table.hash_count(Some("public:temp")), 2);

    let empty = HolderAnnouncement::new(n, Some("public:temp".to_owned()), Vec::new(), 2);
    table.apply_announcement(&empty, now);
    assert!(table.is_empty());
    assert_eq!(table.len(), 0);
    assert_eq!(table.hash_count(Some("public:temp")), 0);
}
