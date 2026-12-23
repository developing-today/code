#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use id_core::holders::{HeldRanges, HolderAnnouncement, ProviderTable};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn truncated_announcement_keeps_previously_known_omitted_hashes() {
    let table = ProviderTable::new();
    let n = node(30);
    let h1 = Hash::from([1u8; 32]);
    let h2 = Hash::from([2u8; 32]);
    let h3 = Hash::from([3u8; 32]);
    let now = Instant::now();

    table.record(Some("public".to_owned()), h1, n, HeldRanges::Complete, now);
    table.record(Some("public".to_owned()), h2, n, HeldRanges::Complete, now);

    let mut partial =
        HolderAnnouncement::new(n, Some("public".to_owned()), vec![h3], 2);
    partial.truncated = true;
    table.apply_announcement(&partial, now);

    assert_eq!(table.holders(Some("public"), &h1).len(), 1);
    assert_eq!(table.holders(Some("public"), &h2).len(), 1);
    assert_eq!(table.holders(Some("public"), &h3).len(), 1);
    assert_eq!(table.hash_count(Some("public")), 3);
}
