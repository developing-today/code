#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::{HOLDER_ANNOUNCEMENT_CAP, HolderAnnouncement};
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
fn announcement_at_exact_cap_is_not_truncated() {
    let hashes: Vec<Hash> = (0..HOLDER_ANNOUNCEMENT_CAP).map(hash_n).collect();
    let ann = HolderAnnouncement::new(node(1), Some("public:docs".to_owned()), hashes, 42);
    assert!(!ann.truncated);
    assert_eq!(ann.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);
    assert_eq!(
        ann.ranges,
        [] as [(iroh_blobs::Hash, id_core::holders::HeldRanges); 0]
    );
    assert_eq!(ann.timestamp_secs, 42);
}

#[test]
fn announcement_above_cap_sets_truncated_and_keeps_prefix() {
    let hashes: Vec<Hash> = (0..=HOLDER_ANNOUNCEMENT_CAP).map(hash_n).collect();
    let ann = HolderAnnouncement::new(node(2), None, hashes, 99);
    assert!(ann.truncated);
    assert_eq!(ann.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);
    assert_eq!(ann.hashes[0], hash_n(0));
    assert_eq!(
        ann.hashes[HOLDER_ANNOUNCEMENT_CAP - 1],
        hash_n(HOLDER_ANNOUNCEMENT_CAP - 1)
    );
}
