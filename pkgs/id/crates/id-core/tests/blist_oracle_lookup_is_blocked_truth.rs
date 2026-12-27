//! `BlockList` oracle: `BlockLookup::is_blocked` fail-open semantics.
//!
//! Refs #10192

use id_core::block_list::{BlockLookup, BlockLookupFailure};

#[test]
fn only_definite_blocked_returns_true_from_is_blocked() {
    assert!(BlockLookup::Blocked.is_blocked());
    assert!(!BlockLookup::Unblocked.is_blocked());
    assert!(!BlockLookup::Indeterminate(BlockLookupFailure::Corrupt).is_blocked());
    assert!(!BlockLookup::Indeterminate(BlockLookupFailure::Storage).is_blocked());
    assert!(!BlockLookup::Indeterminate(BlockLookupFailure::Unavailable).is_blocked());
}
