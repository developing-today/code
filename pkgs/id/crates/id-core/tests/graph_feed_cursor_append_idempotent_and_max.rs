//! Integration tests pinning `FeedLedger::append` sequence allocation,
//! idempotent repeat keys, multi-authority separation, and `SequenceExhausted`.
//!
//! # ABI Boundary Note
//!
//! Host-side Rust integration tests exercising `FeedLedger` and `LedgerError`
//! strictly above the Roc host ABI defined in `pkgs/id/examples/roc-world/ABI.md`
//! and `pkgs/id/examples/roc-world/platform.roc`. No C/Wasm FFI symbols or Roc
//! platform bindings are declared or crossed here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{
    FEED_CURSOR_VERSION, FIRST_PROJECTION_SEQ, FeedLedger, LedgerError,
};

#[test]
fn append_allocates_monotonically_dedups_same_source_and_stops_at_max() {
    assert_eq!(FEED_CURSOR_VERSION, 1);
    assert_eq!(FIRST_PROJECTION_SEQ, 1);

    let mut ledger = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [1; 32], 1, 0);
    let e1 = ledger
        .append("auth-a".to_owned(), 1, 10, "obj-1".to_owned())
        .unwrap();
    assert_eq!(e1.projection_seq, FIRST_PROJECTION_SEQ);
    assert_eq!(ledger.high_water(), 1);

    // Repeating exact source key is idempotent.
    let e1_dup = ledger
        .append("auth-a".to_owned(), 1, 10, "obj-1".to_owned())
        .unwrap();
    assert_eq!(e1_dup, e1);
    assert_eq!(ledger.high_water(), 1);

    // Different authority with identical (epoch, sequence) gets a distinct seq.
    let e2 = ledger
        .append("auth-b".to_owned(), 1, 10, "obj-1".to_owned())
        .unwrap();
    assert_eq!(e2.projection_seq, 2);
    assert_ne!(e2.entry_id, e1.entry_id);
    assert_eq!(ledger.entries().len(), 2);

    // Exhausted high-water mark never wraps.
    let mut full = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [1; 32], 1, u64::MAX);
    assert_eq!(
        full.append("auth-a".to_owned(), 1, 1, "obj".to_owned()),
        Err(LedgerError::SequenceExhausted)
    );
    assert_eq!(full.high_water(), u64::MAX);
}
