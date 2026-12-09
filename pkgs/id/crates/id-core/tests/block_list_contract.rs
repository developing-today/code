#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::block_list::{BlockKind, BlockLookup, BlockLookupFailure};

#[test]
fn block_kind_tag_round_trips_and_rejects_unknown() {
    for kind in [BlockKind::PeerKey, BlockKind::Ip, BlockKind::TopicTag] {
        let tag = kind.tag();
        assert_eq!(BlockKind::from_tag(tag), Some(kind));
    }
    assert_eq!(BlockKind::from_tag(0xFF), None);
}

#[test]
fn block_lookup_and_failure_strings() {
    assert!(BlockLookup::Blocked.is_blocked());
    assert!(!BlockLookup::Unblocked.is_blocked());
    assert!(!BlockLookup::Indeterminate(BlockLookupFailure::Unavailable).is_blocked());

    assert_eq!(BlockLookupFailure::Corrupt.as_str(), "corrupt");
    assert_eq!(BlockLookupFailure::Storage.as_str(), "storage");
    assert_eq!(BlockLookupFailure::Unavailable.as_str(), "unavailable");
}
