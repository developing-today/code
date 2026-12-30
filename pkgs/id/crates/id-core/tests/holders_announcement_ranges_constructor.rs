#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::{HOLDER_ANNOUNCEMENT_CAP, HeldRanges, HolderAnnouncement};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn hash_n(i: usize) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
    Hash::from(bytes)
}

#[test]
fn new_with_ranges_keeps_hashes_and_ranges_in_order() {
    let items = vec![
        (hash_n(1), HeldRanges::Complete),
        (hash_n(2), HeldRanges::Ranges(vec![(0, 64), (128, 256)])),
        (hash_n(3), HeldRanges::Unknown),
    ];
    let ann = HolderAnnouncement::new_with_ranges(node(3), Some("public".to_owned()), items, 10);
    assert!(!ann.truncated);
    assert_eq!(ann.hashes, vec![hash_n(1), hash_n(2), hash_n(3)]);
    assert_eq!(ann.ranges.len(), 3);
    assert_eq!(
        ann.ranges[1].1,
        HeldRanges::Ranges(vec![(0, 64), (128, 256)])
    );
}

#[test]
fn new_with_ranges_truncates_both_vectors_at_cap() {
    let items: Vec<(Hash, HeldRanges)> = (0..(HOLDER_ANNOUNCEMENT_CAP + 5))
        .map(|i| (hash_n(i), HeldRanges::Complete))
        .collect();
    let ann = HolderAnnouncement::new_with_ranges(node(4), None, items, 11);
    assert!(ann.truncated);
    assert_eq!(ann.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);
    assert_eq!(ann.ranges.len(), HOLDER_ANNOUNCEMENT_CAP);
}
