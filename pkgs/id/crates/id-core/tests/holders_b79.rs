#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use id_core::holders::{
    HOLDER_ANNOUNCEMENT_CAP, HeldRanges, HolderAnnouncement, ProviderTable, is_public_world,
    now_secs,
};
use iroh::SecretKey;
use iroh_blobs::Hash;

fn endpoint(seed: u8) -> iroh::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn holder_announcement_enforces_cap_and_marks_truncated() {
    let ep = endpoint(1);
    let hashes: Vec<Hash> = (0..(HOLDER_ANNOUNCEMENT_CAP + 5))
        .map(|i| Hash::new(i.to_le_bytes()))
        .collect();
    let ann = HolderAnnouncement::new(ep, Some("world-a".to_owned()), hashes, now_secs());
    assert_eq!(ann.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);
    assert!(ann.truncated);
}

#[test]
fn provider_table_scopes_by_world_and_evicts_stale_entries() {
    let table = ProviderTable::new();
    assert!(table.is_empty());

    let ep1 = endpoint(2);
    let ep2 = endpoint(3);
    let h1 = Hash::new(b"blob-one");
    let h2 = Hash::new(b"blob-two");
    let now = Instant::now();

    let ann = HolderAnnouncement::new_with_ranges(
        ep1,
        Some("alpha".to_owned()),
        [
            (h1, HeldRanges::Ranges(vec![(0, 4)])),
            (h2, HeldRanges::Complete),
        ],
        1_700_000_000,
    );
    table.apply_announcement(&ann, now);
    table.record(None, h1, ep2, HeldRanges::Unknown, now);

    assert_eq!(table.hash_count(Some("alpha")), 2);
    assert_eq!(table.hash_count(None), 1);
    assert_eq!(table.holders(Some("alpha"), &h1).len(), 1);
    assert_eq!(table.holders(None, &h1).len(), 1);
    assert_eq!(table.len(), 3);

    let removed = table.remove_stale(Duration::ZERO);
    assert_eq!(removed, 3);
    assert!(table.is_empty());
    assert!(is_public_world("public") || !is_public_world("private-world-xyz"));
}
