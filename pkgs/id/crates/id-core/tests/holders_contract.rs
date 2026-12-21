#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::holders::{
    HOLDER_ANNOUNCEMENT_CAP, HeldRanges, HolderAnnouncement, ProviderTable, is_public_world,
};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use std::time::Instant;

#[test]
fn holder_announcement_enforces_cap_and_truncation_flag() {
    let node = SecretKey::from_bytes(&[9u8; 32]).public();
    let hashes: Vec<Hash> = (0..(HOLDER_ANNOUNCEMENT_CAP + 5))
        .map(|i| Hash::new(format!("blob-{i}").as_bytes()))
        .collect();

    let ann = HolderAnnouncement::new(node, None, hashes, 1_700_000_000);
    assert!(ann.truncated);
    assert_eq!(ann.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);
}

#[test]
fn provider_table_records_announcements_and_tracks_ranges() {
    let node = SecretKey::from_bytes(&[10u8; 32]).public();
    let h1 = Hash::new(b"chunk-a");
    let h2 = Hash::new(b"chunk-b");

    let table = ProviderTable::new();
    assert!(table.is_empty());

    let ann = HolderAnnouncement::new_with_ranges(
        node,
        Some("public".to_owned()),
        [
            (h1, HeldRanges::Complete),
            (h2, HeldRanges::Ranges(vec![(0, 4)])),
        ],
        1_700_000_001,
    );
    assert!(!ann.truncated);

    table.apply_announcement(&ann, Instant::now());
    assert!(!table.is_empty());
    assert_eq!(table.hash_count(Some("public")), 2);

    let h1_holders = table.holders(Some("public"), &h1);
    assert_eq!(h1_holders.len(), 1);
    assert_eq!(h1_holders[0].endpoint, node);
    assert_eq!(h1_holders[0].ranges, HeldRanges::Complete);

    assert!(is_public_world("public"));
}
