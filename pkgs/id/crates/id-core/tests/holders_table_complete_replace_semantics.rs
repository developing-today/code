#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use id_core::holders::{HeldRanges, HolderAnnouncement, ProviderTable};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn complete_announcement_replaces_only_sender_in_target_world() {
    let table = ProviderTable::new();
    let sender = node(20);
    let peer = node(21);
    let h1 = Hash::from([1u8; 32]);
    let h2 = Hash::from([2u8; 32]);
    let h3 = Hash::from([3u8; 32]);
    let now = Instant::now();

    table.record(
        Some("public:w".to_owned()),
        h1,
        sender,
        HeldRanges::Complete,
        now,
    );
    table.record(
        Some("public:w".to_owned()),
        h2,
        sender,
        HeldRanges::Complete,
        now,
    );
    table.record(
        Some("public:w".to_owned()),
        h1,
        peer,
        HeldRanges::Complete,
        now,
    );
    table.record(
        Some("public:other".to_owned()),
        h1,
        sender,
        HeldRanges::Complete,
        now,
    );

    let ann = HolderAnnouncement::new_with_ranges(
        sender,
        Some("public:w".to_owned()),
        vec![(h3, HeldRanges::Ranges(vec![(0, 8)]))],
        10,
    );
    table.apply_announcement(&ann, now);

    assert_eq!(table.holders(Some("public:w"), &h1).len(), 1);
    assert_eq!(table.holders(Some("public:w"), &h1)[0].endpoint, peer);
    assert!(table.holders(Some("public:w"), &h2).is_empty());
    assert_eq!(table.holders(Some("public:w"), &h3).len(), 1);
    assert_eq!(
        table.holders(Some("public:w"), &h3)[0].ranges,
        HeldRanges::Ranges(vec![(0, 8)])
    );
    assert_eq!(table.holders(Some("public:other"), &h1).len(), 1);
}
