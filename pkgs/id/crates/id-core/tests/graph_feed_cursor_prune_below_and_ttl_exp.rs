//! Integration tests pinning retention pruning (`prune_below`) and exact
//! `expires_at` TTL boundaries in `id_core::graph::feed_cursor::FeedLedger`.
//!
//! ABI.md drift audit (2026-12-28T15:10:49Z, base 7204b538e651, Refs #20792, Refs #20785):
//! Pure Rust integration test suite exercising `pkgs/id/crates/id-core/src/graph/feed_cursor.rs`.
//! Contains zero `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `#[repr(C)]` FFI symbols;
//! no drift against `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{FeedCursorError, FeedLedger, FrontierPin};

#[test]
fn ttl_boundary_and_prune_below_report_expired() {
    let key = [0x88; 32];
    let mut ledger = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [6; 32], 1, 0);
    ledger
        .append("a".to_owned(), 1, 1, "o1".to_owned())
        .unwrap();
    let cutoff = vec![FrontierPin {
        authority: "a".to_owned(),
        epoch: 1,
        sequence: 10,
    }];
    let (cursor, _) = ledger.latest(&key, &cutoff, 1_000);

    // Exact expires_at == now is valid; now == expires_at + 1 is Expired.
    assert!(ledger.since(&key, cursor.as_bytes(), 1_000).is_ok());
    assert_eq!(
        ledger.since(&key, cursor.as_bytes(), 1_001),
        Err(FeedCursorError::Expired)
    );

    // Append seq 2 and 3, then prune below 2 -> cursor at seq 1 is Expired.
    ledger
        .append("a".to_owned(), 1, 2, "o2".to_owned())
        .unwrap();
    ledger
        .append("a".to_owned(), 1, 3, "o3".to_owned())
        .unwrap();
    ledger.prune_below(2);
    assert_eq!(ledger.entries().len(), 2);
    assert_eq!(
        ledger.since(&key, cursor.as_bytes(), 500),
        Err(FeedCursorError::Expired)
    );
}
