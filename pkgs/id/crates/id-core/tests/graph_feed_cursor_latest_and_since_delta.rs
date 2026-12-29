//! Integration tests pinning `FeedLedger::{latest, since}` forward delta paging
//! and `FeedCursor::{from_bytes, as_bytes}`.
//!
//! ABI.md drift audit (20261228-031324, base `12400e873ebd`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{FeedCursor, FeedLedger, FrontierPin};

#[test]
fn latest_and_since_deliver_deltas_within_pinned_cutoff() {
    let key = [0x42; 32];
    let mut ledger = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [3; 32], 1, 0);
    let e1 = ledger
        .append("a".to_owned(), 1, 1, "o1".to_owned())
        .unwrap();

    let cutoff = vec![FrontierPin {
        authority: "a".to_owned(),
        epoch: 1,
        sequence: 5,
    }];
    let (cursor, first_page) = ledger.latest(&key, &cutoff, 1_000);
    assert_eq!(first_page, vec![e1]);

    // Round-trip cursor bytes through FeedCursor wrapper.
    let wrapped = FeedCursor::from_bytes(cursor.as_bytes().to_vec());
    assert_eq!(wrapped, cursor);

    // No new entries yet -> empty delta, identical cursor.
    let (c_same, empty) = ledger.since(&key, wrapped.as_bytes(), 500).unwrap();
    assert_eq!(empty, [] as [id_core::graph::feed_cursor::FeedEntry; 0]);
    assert_eq!(c_same, cursor);

    // Append one entry within cutoff (seq 3) and one beyond cutoff (seq 9).
    let e2 = ledger
        .append("a".to_owned(), 1, 3, "o2".to_owned())
        .unwrap();
    let _e3 = ledger
        .append("a".to_owned(), 1, 9, "o3".to_owned())
        .unwrap();

    let (c_next, delta) = ledger.since(&key, c_same.as_bytes(), 500).unwrap();
    assert_eq!(delta, vec![e2]);

    let (_, tail) = ledger.since(&key, c_next.as_bytes(), 500).unwrap();
    assert_eq!(tail, [] as [id_core::graph::feed_cursor::FeedEntry; 0]);
}
