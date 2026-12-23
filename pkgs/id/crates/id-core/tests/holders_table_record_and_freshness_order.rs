#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use id_core::holders::{HeldRanges, ProviderTable};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn holders_are_returned_freshest_first_and_refresh_updates_ranges() {
    let table = ProviderTable::new();
    let hash = Hash::from([7u8; 32]);
    let older = node(10);
    let newer = node(11);
    let t0 = Instant::now();
    let t1 = t0 + Duration::from_secs(5);
    let t2 = t0 + Duration::from_secs(10);

    table.record(None, hash, older, HeldRanges::Unknown, t0);
    table.record(None, hash, newer, HeldRanges::Complete, t1);

    let first = table.holders(None, &hash);
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].endpoint, newer);
    assert_eq!(first[1].endpoint, older);

    table.record(None, hash, older, HeldRanges::Ranges(vec![(0, 16)]), t2);
    let refreshed = table.holders(None, &hash);
    assert_eq!(refreshed.len(), 2);
    assert_eq!(refreshed[0].endpoint, older);
    assert_eq!(refreshed[0].ranges, HeldRanges::Ranges(vec![(0, 16)]));
}
