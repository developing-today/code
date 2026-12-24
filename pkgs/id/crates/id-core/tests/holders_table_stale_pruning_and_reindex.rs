#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use id_core::holders::{HeldRanges, HolderAnnouncement, ProviderTable};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn remove_stale_prunes_old_entries_and_leaves_fresh_ones_intact() {
    let table = ProviderTable::new();
    let n = node(40);
    let old_hash = Hash::from([1u8; 32]);
    let new_hash = Hash::from([2u8; 32]);

    table.record(
        Some("public".to_owned()),
        old_hash,
        n,
        HeldRanges::Complete,
        Instant::now(),
    );
    std::thread::sleep(Duration::from_millis(5));
    let removed = table.remove_stale(Duration::from_millis(1));
    assert_eq!(removed, 1);
    assert!(table.is_empty());

    table.apply_announcement(
        &HolderAnnouncement::new(n, Some("public".to_owned()), vec![new_hash], 5),
        Instant::now(),
    );
    assert_eq!(table.remove_stale(Duration::from_secs(60)), 0);
    assert!(table.holders(Some("public"), &old_hash).is_empty());
    assert_eq!(table.holders(Some("public"), &new_hash).len(), 1);
}
