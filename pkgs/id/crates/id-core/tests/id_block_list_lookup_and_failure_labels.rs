#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::block_list::{BlockLookup, BlockLookupFailure};

#[test]
fn block_lookup_is_blocked_fails_open_for_indeterminate_outcomes() {
    assert!(BlockLookup::Blocked.is_blocked());
    assert!(!BlockLookup::Unblocked.is_blocked());
    assert!(!BlockLookup::Indeterminate(BlockLookupFailure::Corrupt).is_blocked());
    assert!(!BlockLookup::Indeterminate(BlockLookupFailure::Storage).is_blocked());
    assert!(!BlockLookup::Indeterminate(BlockLookupFailure::Unavailable).is_blocked());
}

#[test]
fn block_lookup_failure_operator_labels_are_stable() {
    assert_eq!(BlockLookupFailure::Corrupt.as_str(), "corrupt block row");
    assert_eq!(
        BlockLookupFailure::Storage.as_str(),
        "block storage read failed"
    );
    assert_eq!(
        BlockLookupFailure::Unavailable.as_str(),
        "block list unavailable"
    );
}
