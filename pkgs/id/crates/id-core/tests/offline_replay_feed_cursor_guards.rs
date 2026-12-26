//! Defensive offline-replay verification tests for scoped social-feed freshness
//! cursors (`id_core::graph::feed_cursor`, Refs #10268).
//!
//! Covers BLAKE3 MAC tamper detection, cross-tenant/cross-query cursor replay
//! rejection, generation/retention/reset/TTL expiration (never silent empty
//! delta), multi-authority projection ordering, idempotency, sequence-exhaustion
//! fail-closed handling, and pinned frontier-vector snapshot isolation.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use id_core::graph::feed_cursor::{
    FeedCursorError, FeedLedger, FrontierPin, LedgerError,
};

fn key(seed: u8) -> [u8; 32] {
    [seed; 32]
}

fn pin(authority: &str, epoch: u64, sequence: u64) -> FrontierPin {
    FrontierPin {
        authority: authority.to_owned(),
        epoch,
        sequence,
    }
}

#[test]
fn feed_cursor_rejects_mac_tamper_wrong_key_and_cross_tenant_or_query_replay() {
    let server_key = key(0x11);
    let wrong_key = key(0x22);
    let query_a = key(0xA1);
    let query_b = key(0xB2);

    let mut ledger = FeedLedger::new("srv-1".to_owned(), "tenant-a".to_owned(), query_a, 1, 0);
    ledger
        .append("auth-1".to_owned(), 1, 1, "obj-1".to_owned())
        .expect("append obj-1");

    let cutoff = vec![pin("auth-1", 1, 10)];
    let (cursor, page) = ledger.latest(&server_key, &cutoff, 10_000);
    assert_eq!(page.len(), 1);

    // Bit-flip tamper on the opaque cursor bytes must fail closed with Mismatch.
    let mut tampered = cursor.as_bytes().to_vec();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert_eq!(
        ledger.since(&server_key, &tampered, 1_000),
        Err(FeedCursorError::Mismatch)
    );

    // Wrong server key must fail closed with Mismatch.
    assert_eq!(
        ledger.since(&wrong_key, cursor.as_bytes(), 1_000),
        Err(FeedCursorError::Mismatch)
    );

    // Cross-tenant replay must fail closed with Mismatch.
    let other_tenant = FeedLedger::new("srv-1".to_owned(), "tenant-b".to_owned(), query_a, 1, 0);
    assert_eq!(
        other_tenant.since(&server_key, cursor.as_bytes(), 1_000),
        Err(FeedCursorError::Mismatch)
    );

    // Cross-query replay must fail closed with Mismatch.
    let other_query = FeedLedger::new("srv-1".to_owned(), "tenant-a".to_owned(), query_b, 1, 0);
    assert_eq!(
        other_query.since(&server_key, cursor.as_bytes(), 1_000),
        Err(FeedCursorError::Mismatch)
    );
}

#[test]
fn feed_cursor_expires_on_generation_rotation_retention_prune_reset_and_ttl() {
    let server_key = key(0x33);
    let query = key(0xC3);
    let mut ledger = FeedLedger::new("srv-1".to_owned(), "tenant-a".to_owned(), query, 1, 0);
    let e1 = ledger
        .append("auth-1".to_owned(), 1, 1, "obj-1".to_owned())
        .expect("append 1");
    let e2 = ledger
        .append("auth-1".to_owned(), 1, 2, "obj-2".to_owned())
        .expect("append 2");
    assert_eq!(e1.projection_seq, 1);
    assert_eq!(e2.projection_seq, 2);

    let cutoff = vec![pin("auth-1", 1, 10)];
    let (cursor, _) = ledger.latest(&server_key, &cutoff, 5_000);

    // TTL expiration: current main contract expires a cursor only once
    // `now` is *past* `expires_at` (`validate`: `expires_at < now`), so
    // `now == expires_at` still serves and `now == expires_at + 1` expires.
    assert!(ledger.since(&server_key, cursor.as_bytes(), 5_000).is_ok());
    assert_eq!(
        ledger.since(&server_key, cursor.as_bytes(), 5_001),
        Err(FeedCursorError::Expired)
    );

    // Retention pruning past the cursor's last_seq.
    let mut pruned = ledger.clone();
    pruned.prune_below(3);
    assert_eq!(
        pruned.since(&server_key, cursor.as_bytes(), 1_000),
        Err(FeedCursorError::Expired)
    );

    // Generation rotation invalidates prior cursors without reusing sequences.
    let mut rotated = ledger.clone();
    rotated.advance_generation(2);
    assert_eq!(
        rotated.since(&server_key, cursor.as_bytes(), 1_000),
        Err(FeedCursorError::Expired)
    );
    let e3 = rotated
        .append("auth-1".to_owned(), 1, 3, "obj-3".to_owned())
        .expect("append 3");
    assert_eq!(e3.projection_seq, 3);

    // Ledger reset rotates generation and retains high_water so sequences never repeat.
    ledger.reset(3);
    assert_eq!(
        ledger.since(&server_key, cursor.as_bytes(), 1_000),
        Err(FeedCursorError::Expired)
    );
    let after_reset = ledger
        .append("auth-1".to_owned(), 1, 1, "obj-1".to_owned())
        .expect("append after reset");
    assert_eq!(after_reset.projection_seq, 3);
}

#[test]
fn feed_ledger_append_idempotency_multi_authority_order_and_exhaustion() {
    let mut ledger = FeedLedger::new("srv-1".to_owned(), "tenant-a".to_owned(), key(0x44), 1, 0);

    let first = ledger
        .append("auth-a".to_owned(), 1, 1, "obj-x".to_owned())
        .expect("append first");
    let dup = ledger
        .append("auth-a".to_owned(), 1, 1, "obj-x".to_owned())
        .expect("idempotent duplicate");
    assert_eq!(first, dup);
    assert_eq!(ledger.high_water(), 1);

    // Different authority at the exact same (epoch, sequence) gets a distinct projection_seq.
    let other_auth = ledger
        .append("auth-b".to_owned(), 1, 1, "obj-x".to_owned())
        .expect("append other authority");
    assert_eq!(other_auth.projection_seq, 2);
    assert_ne!(first.entry_id, other_auth.entry_id);

    // Sequence exhaustion fails closed instead of wrapping to 0.
    let mut max_ledger = FeedLedger::new(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        key(0x44),
        1,
        u64::MAX,
    );
    assert_eq!(
        max_ledger.append("auth-a".to_owned(), 1, 1, "obj-overflow".to_owned()),
        Err(LedgerError::SequenceExhausted)
    );
}

#[test]
fn feed_ledger_restore_preserves_high_water_and_pinned_cutoff_isolation() {
    let server_key = key(0x55);
    let query = key(0xD5);
    let mut orig = FeedLedger::new("srv-1".to_owned(), "tenant-a".to_owned(), query, 1, 0);
    let e1 = orig
        .append("auth-a".to_owned(), 1, 1, "a1".to_owned())
        .expect("e1");
    let e2 = orig
        .append("auth-a".to_owned(), 1, 2, "a2".to_owned())
        .expect("e2");
    let _e3 = orig
        .append("auth-b".to_owned(), 1, 1, "b1".to_owned())
        .expect("e3");

    // Even if durable_high_water is stale (0), restore clamps to max(entries) = 3.
    let mut restored = FeedLedger::restore(
        "srv-1".to_owned(),
        "tenant-a".to_owned(),
        query,
        1,
        0,
        orig.entries().to_vec(),
    );
    assert_eq!(restored.high_water(), 3);
    let e4 = restored
        .append("auth-a".to_owned(), 1, 3, "a3".to_owned())
        .expect("e4");
    assert_eq!(e4.projection_seq, 4);

    // Pinning only auth-a up to (1, 2) excludes auth-b and auth-a (1, 3).
    let cutoff = vec![pin("auth-a", 1, 2)];
    let (cursor, page) = restored.latest(&server_key, &cutoff, 10_000);
    assert_eq!(page, vec![e1.clone(), e2]);

    let (_, older) = restored
        .before(&server_key, cursor.as_bytes(), 1_000)
        .expect("before page");
    assert_eq!(older, vec![e1]);
}
