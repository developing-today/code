#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::feed_cursor`.
//!
//! Covers append idempotency, sequence exhaustion at `u64::MAX`,
//! frontier-pinned snapshots, `latest`/`since`/`before` cursor paging,
//! generation rotation, retention pruning, reset high-water preservation,
//! restore monotonicity, and cursor mismatch/expiry errors.

use id_core::graph::feed_cursor::{
    FEED_CURSOR_VERSION, FIRST_PROJECTION_SEQ, FeedCursorError, FeedLedger, FrontierPin,
    LedgerError,
};

const SERVER_KEY: [u8; 32] = [0x42; 32];
const WRONG_KEY: [u8; 32] = [0x99; 32];
const QUERY_A: [u8; 32] = [0x11; 32];
const QUERY_B: [u8; 32] = [0x22; 32];

fn pin(authority: &str, epoch: u64, sequence: u64) -> FrontierPin {
    FrontierPin {
        authority: authority.to_owned(),
        epoch,
        sequence,
    }
}

#[test]
fn spec_table_append_idempotency_and_sequence_exhaustion() {
    assert_eq!(FEED_CURSOR_VERSION, 1);
    assert_eq!(FIRST_PROJECTION_SEQ, 1);

    let mut ledger = FeedLedger::new("srv-1".to_owned(), "ten-1".to_owned(), QUERY_A, 1, 0);
    let e1 = ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .unwrap();
    let e1_dup = ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .unwrap();
    let e2 = ledger
        .append("auth-a".to_owned(), 1, 2, "obj-2".to_owned())
        .unwrap();

    assert_eq!(e1.projection_seq, FIRST_PROJECTION_SEQ);
    assert_eq!(e1_dup, e1);
    assert_eq!(e2.projection_seq, 2);
    assert_eq!(ledger.high_water(), 2);
    assert_eq!(ledger.entries().len(), 2);

    let mut maxed = FeedLedger::new(
        "srv-1".to_owned(),
        "ten-1".to_owned(),
        QUERY_A,
        1,
        u64::MAX,
    );
    assert_eq!(
        maxed.append("auth-a".to_owned(), 1, 1, "obj-max".to_owned()),
        Err(LedgerError::SequenceExhausted)
    );
}

#[test]
fn spec_table_snapshot_cutoff_and_since_before_paging() {
    let mut ledger = FeedLedger::new("srv-1".to_owned(), "ten-1".to_owned(), QUERY_A, 1, 0);
    let e1 = ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .unwrap();
    let e2 = ledger
        .append("auth-b".to_owned(), 1, 1, "obj-2".to_owned())
        .unwrap();
    let _e3 = ledger
        .append("auth-a".to_owned(), 1, 2, "obj-3".to_owned())
        .unwrap();

    let cutoff_v1 = vec![pin("auth-a", 1, 1), pin("auth-b", 1, 1)];
    let (cursor, page) = ledger.latest(&SERVER_KEY, &cutoff_v1, 1_000);
    assert_eq!(page, vec![e1.clone(), e2.clone()]);
    assert!(!cursor.as_bytes().is_empty());

    let (_next_cursor, since_page) = ledger.since(&SERVER_KEY, cursor.as_bytes(), 500).unwrap();
    assert!(since_page.is_empty());

    let (back_cursor, before_page) = ledger.before(&SERVER_KEY, cursor.as_bytes(), 500).unwrap();
    assert_eq!(before_page, vec![e1.clone()]);

    let (_fwd_cursor, fwd_page) = ledger
        .since(&SERVER_KEY, back_cursor.as_bytes(), 500)
        .unwrap();
    assert_eq!(fwd_page, vec![e2]);
}

#[test]
fn spec_table_cursor_errors_generation_prune_reset_and_restore() {
    let mut ledger = FeedLedger::new("srv-1".to_owned(), "ten-1".to_owned(), QUERY_A, 1, 0);
    ledger
        .append("auth-a".to_owned(), 1, 1, "obj-1".to_owned())
        .unwrap();
    ledger
        .append("auth-a".to_owned(), 1, 2, "obj-2".to_owned())
        .unwrap();
    let cutoff = vec![pin("auth-a", 1, 2)];
    let (cursor, _) = ledger.latest(&SERVER_KEY, &cutoff, 100);

    assert_eq!(
        ledger.since(&WRONG_KEY, cursor.as_bytes(), 50),
        Err(FeedCursorError::Mismatch)
    );
    assert_eq!(
        ledger.since(&SERVER_KEY, b"not-a-cursor", 50),
        Err(FeedCursorError::Mismatch)
    );
    assert_eq!(
        ledger.since(&SERVER_KEY, cursor.as_bytes(), 101),
        Err(FeedCursorError::Expired)
    );

    let other_query = FeedLedger::new("srv-1".to_owned(), "ten-1".to_owned(), QUERY_B, 1, 0);
    assert_eq!(
        other_query.since(&SERVER_KEY, cursor.as_bytes(), 50),
        Err(FeedCursorError::Mismatch)
    );

    let mut pruned = ledger.clone();
    pruned.prune_below(3);
    assert!(pruned.entries().is_empty());
    assert_eq!(
        pruned.since(&SERVER_KEY, cursor.as_bytes(), 50),
        Err(FeedCursorError::Expired)
    );

    let mut rotated = ledger.clone();
    rotated.advance_generation(2);
    assert_eq!(rotated.scope().generation, 2);
    assert_eq!(
        rotated.since(&SERVER_KEY, cursor.as_bytes(), 50),
        Err(FeedCursorError::Expired)
    );

    let saved_entries = ledger.entries().to_vec();
    ledger.reset(3);
    assert!(ledger.entries().is_empty());
    assert_eq!(ledger.high_water(), 2);
    let post_reset = ledger
        .append("auth-a".to_owned(), 2, 1, "obj-after-reset".to_owned())
        .unwrap();
    assert_eq!(post_reset.projection_seq, 3);

    let mut restored = FeedLedger::restore(
        "srv-1".to_owned(),
        "ten-1".to_owned(),
        QUERY_A,
        1,
        1,
        saved_entries,
    );
    assert_eq!(restored.high_water(), 2);
    let next = restored
        .append("auth-a".to_owned(), 1, 3, "obj-3".to_owned())
        .unwrap();
    assert_eq!(next.projection_seq, 3);
}
