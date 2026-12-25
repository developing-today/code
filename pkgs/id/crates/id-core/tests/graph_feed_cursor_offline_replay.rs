//! Defensive offline-replay verification tests for `id_core::graph::feed_cursor`.
//!
//! Covers cursor expiry boundaries (`expires_at == now` vs `expires_at < now`),
//! MAC/scope/tamper rejection (`FeedCursorError::Mismatch`), generation advance,
//! `prune_below`, and `reset` invalidation without sequence reuse, `append`
//! idempotency and `u64::MAX` exhaustion (`LedgerError::SequenceExhausted`),
//! `restore` durable high-water floor preservation, and frontier-pin snapshot
//! filtering across authorities.
//!
//! Refs #10268.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{
    FEED_CURSOR_VERSION, FIRST_PROJECTION_SEQ, FeedCursor, FeedCursorError, FeedEntry,
    FeedLedger, FrontierPin, LedgerError, SourcePosition,
};

fn key(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn query_hash(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn pin(authority: &str, epoch: u64, sequence: u64) -> FrontierPin {
    FrontierPin {
        authority: authority.to_owned(),
        epoch,
        sequence,
    }
}

#[test]
fn cursor_expiry_boundary_accepts_equal_now_and_rejects_past_now() {
    let mut ledger = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x11),
        1,
        0,
    );
    ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .expect("append 1");
    ledger
        .append("auth-a".to_owned(), 1, 2, "obj-2".to_owned())
        .expect("append 2");

    let sk = key(0xaa);
    let cutoff = [pin("auth-a", 1, 2)];
    let (cursor, entries) = ledger.latest(&sk, &cutoff, 1_000);
    assert_eq!(entries.len(), 2);

    // At exact expiry timestamp (`expires_at == now`), cursor is still valid.
    let (_next, since_page) = ledger
        .since(&sk, cursor.as_bytes(), 1_000)
        .expect("cursor valid at exact expires_at");
    assert!(since_page.is_empty());

    let (_prev, before_page) = ledger
        .before(&sk, cursor.as_bytes(), 1_000)
        .expect("before valid at exact expires_at");
    assert_eq!(before_page.len(), 1);
    assert_eq!(before_page[0].projection_seq, FIRST_PROJECTION_SEQ);

    // One tick past `expires_at` (`expires_at < now`), both directions fail with Expired.
    assert_eq!(
        ledger.since(&sk, cursor.as_bytes(), 1_001),
        Err(FeedCursorError::Expired)
    );
    assert_eq!(
        ledger.before(&sk, cursor.as_bytes(), 1_001),
        Err(FeedCursorError::Expired)
    );
}

#[test]
fn tampered_bytes_wrong_key_and_scope_mismatch_return_mismatch() {
    let mut ledger = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x22),
        1,
        0,
    );
    ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .expect("append");

    let sk = key(0x33);
    let wrong_sk = key(0x44);
    let (cursor, _) = ledger.latest(&sk, &[pin("auth-a", 1, 1)], 5_000);

    // Wrong server key -> Mismatch.
    assert_eq!(
        ledger.since(&wrong_sk, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Single bit flip in opaque cursor bytes -> Mismatch.
    let mut flipped = cursor.as_bytes().to_vec();
    assert!(!flipped.is_empty());
    let last_idx = flipped.len() - 1;
    flipped[last_idx] ^= 0x01;
    assert_eq!(
        ledger.since(&sk, &flipped, 100),
        Err(FeedCursorError::Mismatch)
    );

    // Malformed CBOR bytes -> Mismatch.
    let garbage = FeedCursor::from_bytes(vec![0xff, 0x00, 0xfe]);
    assert_eq!(
        ledger.since(&sk, garbage.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Different tenant with same key -> Mismatch.
    let other_tenant = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-b".to_owned(),
        query_hash(0x22),
        1,
        1,
    );
    assert_eq!(
        other_tenant.since(&sk, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Different query hash with same tenant and key -> Mismatch.
    let other_query = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x99),
        1,
        1,
    );
    assert_eq!(
        other_query.since(&sk, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );
}

#[test]
fn prune_below_generation_advance_and_reset_expire_old_cursors_without_seq_reuse() {
    let mut ledger = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x10),
        1,
        0,
    );
    let e1 = ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .expect("e1");
    let _e2 = ledger
        .append("auth-a".to_owned(), 1, 2, "obj-2".to_owned())
        .expect("e2");
    let e3 = ledger
        .append("auth-a".to_owned(), 1, 3, "obj-3".to_owned())
        .expect("e3");
    assert_eq!(e1.projection_seq, 1);
    assert_eq!(e3.projection_seq, 3);

    let sk = key(0x55);
    let (cursor_at_1, _) = ledger.latest(&sk, &[pin("auth-a", 1, 1)], 9_000);
    let (cursor_at_3, _) = ledger.latest(&sk, &[pin("auth-a", 1, 3)], 9_000);

    // Pruning below seq 2 expires the cursor positioned at seq 1, while seq 3 stays live.
    ledger.prune_below(2);
    assert_eq!(
        ledger.since(&sk, cursor_at_1.as_bytes(), 100),
        Err(FeedCursorError::Expired)
    );
    assert!(ledger.since(&sk, cursor_at_3.as_bytes(), 100).is_ok());

    // Advancing generation expires all prior-generation cursors.
    ledger.advance_generation(2);
    assert_eq!(ledger.scope().generation, 2);
    assert_eq!(
        ledger.since(&sk, cursor_at_3.as_bytes(), 100),
        Err(FeedCursorError::Expired)
    );

    // Reset clears entries and advances generation while preserving high_water (no seq reuse).
    ledger.reset(3);
    assert!(ledger.entries().is_empty());
    assert_eq!(ledger.high_water(), 3);
    let e4 = ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .expect("post-reset append");
    assert_eq!(e4.projection_seq, 4);
    assert_eq!(ledger.high_water(), 4);
}

#[test]
fn append_is_idempotent_and_exhausts_cleanly_at_u64_max() {
    let mut ledger = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x01),
        1,
        0,
    );
    let first = ledger
        .append("auth-a".to_owned(), 2, 7, "obj-x".to_owned())
        .expect("first append");
    let dup = ledger
        .append("auth-a".to_owned(), 2, 7, "obj-x".to_owned())
        .expect("duplicate append");
    assert_eq!(first, dup);
    assert_eq!(first.projection_seq, FIRST_PROJECTION_SEQ);
    assert_eq!(ledger.high_water(), FIRST_PROJECTION_SEQ);
    assert_eq!(ledger.entries().len(), 1);

    // High-water at u64::MAX must return SequenceExhausted instead of wrapping.
    let mut full = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x01),
        1,
        u64::MAX,
    );
    assert_eq!(
        full.append("auth-a".to_owned(), 1, 1, "obj-overflow".to_owned()),
        Err(LedgerError::SequenceExhausted)
    );
    assert_eq!(full.high_water(), u64::MAX);
}

#[test]
fn restore_honors_max_of_durable_high_water_and_restored_entries() {
    let entry_10 = FeedEntry {
        projection_seq: 10,
        entry_id: "seq-10".to_owned(),
        source: SourcePosition {
            authority: "auth-a".to_owned(),
            epoch: 1,
            sequence: 10,
            object_id: "obj-10".to_owned(),
        },
    };

    // Durable high-water (50) exceeds max entry seq (10): next append allocates 51.
    let mut from_higher_hw = FeedLedger::restore(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x02),
        1,
        50,
        vec![entry_10.clone()],
    );
    assert_eq!(from_higher_hw.high_water(), 50);
    let next_a = from_higher_hw
        .append("auth-a".to_owned(), 1, 11, "obj-11".to_owned())
        .expect("append after restore");
    assert_eq!(next_a.projection_seq, 51);

    // Entry seq (10) exceeds stale durable high-water (5): next append allocates 11.
    let mut from_higher_entry = FeedLedger::restore(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x02),
        1,
        5,
        vec![entry_10],
    );
    assert_eq!(from_higher_entry.high_water(), 10);
    let next_b = from_higher_entry
        .append("auth-a".to_owned(), 1, 11, "obj-11".to_owned())
        .expect("append after restore");
    assert_eq!(next_b.projection_seq, 11);
}

#[test]
fn frontier_pin_snapshot_filters_by_authority_epoch_and_sequence() {
    assert_eq!(FEED_CURSOR_VERSION, 1);
    assert_eq!(FIRST_PROJECTION_SEQ, 1);

    let mut ledger = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query_hash(0x07),
        1,
        0,
    );
    ledger
        .append("auth-a".to_owned(), 1, 1, "a-1".to_owned())
        .expect("a-1");
    ledger
        .append("auth-a".to_owned(), 1, 2, "a-2".to_owned())
        .expect("a-2");
    ledger
        .append("auth-a".to_owned(), 2, 1, "a-3".to_owned())
        .expect("a-3");
    ledger
        .append("auth-b".to_owned(), 1, 1, "b-1".to_owned())
        .expect("b-1");

    let snap = ledger.snapshot(&[pin("auth-a", 1, 2)]);
    let ids: Vec<&str> = snap.iter().map(|e| e.source.object_id.as_str()).collect();
    assert_eq!(ids, vec!["a-1", "a-2"]);

    let snap_both = ledger.snapshot(&[pin("auth-a", 2, 1), pin("auth-b", 1, 1)]);
    let ids_both: Vec<&str> = snap_both
        .iter()
        .map(|e| e.source.object_id.as_str())
        .collect();
    assert_eq!(ids_both, vec!["a-1", "a-2", "a-3", "b-1"]);
}
