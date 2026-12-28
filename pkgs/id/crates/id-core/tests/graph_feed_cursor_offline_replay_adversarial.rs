//! Defensive offline-replay adversarial tests for `id_core::graph::feed_cursor`.
//!
//! Covers fail-closed MAC/scope isolation, generation/retention/expiry invalidation,
//! reset and short high-water restore non-reuse, pinned frontier cutoff isolation
//! with canonical pin ordering, and `u64::MAX` exhaustion with idempotent replay.

use id_core::graph::feed_cursor::{FeedCursorError, FeedLedger, FrontierPin, LedgerError};

fn server_key(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn query_fp(byte: u8) -> [u8; 32] {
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
fn offline_replay_cross_tenant_cross_query_and_wrong_key_cursors_fail_closed_with_mismatch()
-> Result<(), String> {
    let key_a = server_key(0xA1);
    let key_b = server_key(0xB2);
    let query_a = query_fp(0x11);
    let query_b = query_fp(0x22);

    let mut ledger = FeedLedger::new("srv-1".into(), "tenant-a".into(), query_a, 1, 0);
    ledger
        .append("auth-a".into(), 1, 1, "obj-1".into())
        .map_err(|err| format!("append 1 failed: {err:?}"))?;
    ledger
        .append("auth-a".into(), 1, 2, "obj-2".into())
        .map_err(|err| format!("append 2 failed: {err:?}"))?;

    let cutoff = vec![pin("auth-a", 1, 2)];
    let (cursor, page) = ledger.latest(&key_a, &cutoff, 1_000);
    assert_eq!(page.len(), 2);

    // Wrong server key must fail closed on both forward and backward paging.
    assert_eq!(
        ledger.since(&key_b, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );
    assert_eq!(
        ledger.before(&key_b, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Cross-tenant replay with matching key, query, generation, and high-water must fail closed.
    let other_tenant = FeedLedger::new("srv-1".into(), "tenant-b".into(), query_a, 1, 2);
    assert_eq!(
        other_tenant.since(&key_a, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );
    assert_eq!(
        other_tenant.before(&key_a, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Cross-query replay with matching key, tenant, generation, and high-water must fail closed.
    let other_query = FeedLedger::new("srv-1".into(), "tenant-a".into(), query_b, 1, 2);
    assert_eq!(
        other_query.since(&key_a, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );
    assert_eq!(
        other_query.before(&key_a, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Truncated or empty CBOR cursor payloads must fail closed with Mismatch.
    assert_eq!(
        ledger.since(&key_a, &[], 100),
        Err(FeedCursorError::Mismatch)
    );
    let prefix = cursor
        .as_bytes()
        .get(..4)
        .ok_or_else(|| "cursor unexpectedly shorter than 4 bytes".to_owned())?;
    assert_eq!(
        ledger.since(&key_a, prefix, 100),
        Err(FeedCursorError::Mismatch)
    );

    Ok(())
}

#[test]
fn offline_replay_generation_rotation_retention_prune_and_expiry_invalidate_stale_cursors()
-> Result<(), String> {
    let key = server_key(0x5A);
    let query = query_fp(0x33);

    let mut ledger = FeedLedger::new("srv-1".into(), "tenant-a".into(), query, 1, 0);
    ledger
        .append("auth-a".into(), 1, 1, "obj-1".into())
        .map_err(|err| format!("append 1 failed: {err:?}"))?;
    ledger
        .append("auth-a".into(), 1, 2, "obj-2".into())
        .map_err(|err| format!("append 2 failed: {err:?}"))?;
    ledger
        .append("auth-a".into(), 1, 3, "obj-3".into())
        .map_err(|err| format!("append 3 failed: {err:?}"))?;

    let (cursor_seq1, page1) = ledger.latest(&key, &[pin("auth-a", 1, 1)], 500);
    assert_eq!(page1.len(), 1);
    let (cursor_seq3, page3) = ledger.latest(&key, &[pin("auth-a", 1, 3)], 500);
    assert_eq!(page3.len(), 3);

    // Boundary check: now == expires_at succeeds, now > expires_at fails closed as Expired.
    let (_, empty_at_boundary) = ledger
        .since(&key, cursor_seq3.as_bytes(), 500)
        .map_err(|err| format!("since at expires_at boundary failed: {err:?}"))?;
    assert!(empty_at_boundary.is_empty());
    assert_eq!(
        ledger.since(&key, cursor_seq3.as_bytes(), 501),
        Err(FeedCursorError::Expired)
    );
    assert_eq!(
        ledger.before(&key, cursor_seq3.as_bytes(), 501),
        Err(FeedCursorError::Expired)
    );

    // Pruning below seq 2 invalidates cursor_seq1 while keeping cursor_seq3 valid over retained entries.
    ledger.prune_below(2);
    assert_eq!(
        ledger.since(&key, cursor_seq1.as_bytes(), 200),
        Err(FeedCursorError::Expired)
    );
    let (_, before_page) = ledger
        .before(&key, cursor_seq3.as_bytes(), 200)
        .map_err(|err| format!("before after prune failed: {err:?}"))?;
    let before_seqs: Vec<u64> = before_page.iter().map(|e| e.projection_seq).collect();
    assert_eq!(before_seqs, vec![2]);

    // Generation rotation invalidates all prior-generation cursors without reusing sequences.
    ledger.advance_generation(2);
    assert_eq!(
        ledger.since(&key, cursor_seq3.as_bytes(), 100),
        Err(FeedCursorError::Expired)
    );
    assert_eq!(ledger.high_water(), 3);
    let next_entry = ledger
        .append("auth-a".into(), 1, 4, "obj-4".into())
        .map_err(|err| format!("append 4 failed: {err:?}"))?;
    assert_eq!(next_entry.projection_seq, 4);

    Ok(())
}

#[test]
fn offline_replay_reset_and_short_high_water_restore_prevent_sequence_reuse_and_invalidate_cursors()
-> Result<(), String> {
    let key = server_key(0x7C);
    let query = query_fp(0x44);

    let mut ledger = FeedLedger::new("srv-1".into(), "tenant-a".into(), query, 1, 0);
    ledger
        .append("auth-a".into(), 1, 1, "obj-1".into())
        .map_err(|err| format!("append 1 failed: {err:?}"))?;
    ledger
        .append("auth-a".into(), 1, 2, "obj-2".into())
        .map_err(|err| format!("append 2 failed: {err:?}"))?;

    let (old_cursor, _) = ledger.latest(&key, &[pin("auth-a", 1, 2)], 10_000);

    // Reset clears entries and rotates generation while preserving durable high_water.
    ledger.reset(2);
    assert!(ledger.entries().is_empty());
    assert_eq!(ledger.high_water(), 2);
    assert_eq!(
        ledger.since(&key, old_cursor.as_bytes(), 100),
        Err(FeedCursorError::Expired)
    );

    // Re-appending the same source key after reset must allocate seq 3, never reusing seq 1 or 2.
    let replayed = ledger
        .append("auth-a".into(), 1, 1, "obj-1".into())
        .map_err(|err| format!("post-reset append failed: {err:?}"))?;
    assert_eq!(replayed.projection_seq, 3);

    // Restoring with a lagging durable_high_water (1 < max entry seq 3) must clamp to 3.
    let persisted = ledger.entries().to_vec();
    let mut restored = FeedLedger::restore("srv-1".into(), "tenant-a".into(), query, 2, 1, persisted);
    assert_eq!(restored.high_water(), 3);

    let idempotent = restored
        .append("auth-a".into(), 1, 1, "obj-1".into())
        .map_err(|err| format!("idempotent restore append failed: {err:?}"))?;
    assert_eq!(idempotent.projection_seq, 3);

    let fresh = restored
        .append("auth-a".into(), 1, 3, "obj-3".into())
        .map_err(|err| format!("fresh restore append failed: {err:?}"))?;
    assert_eq!(fresh.projection_seq, 4);

    Ok(())
}

#[test]
fn offline_replay_pinned_frontier_cutoff_isolates_late_arrivals_and_unpinned_authorities()
-> Result<(), String> {
    let key = server_key(0x9E);
    let query = query_fp(0x55);

    let mut ledger = FeedLedger::new("srv-1".into(), "tenant-a".into(), query, 1, 0);
    let e1 = ledger
        .append("auth-a".into(), 1, 1, "obj-a1".into())
        .map_err(|err| format!("append a1 failed: {err:?}"))?;
    ledger
        .append("auth-a".into(), 1, 2, "obj-a2".into())
        .map_err(|err| format!("append a2 failed: {err:?}"))?;
    ledger
        .append("auth-b".into(), 1, 1, "obj-b1".into())
        .map_err(|err| format!("append b1 failed: {err:?}"))?;

    // Pin strictly to auth-a@(1, 1): auth-a@(1, 2) and unpinned auth-b must be invisible.
    let (pinned_cursor, first_page) = ledger.latest(&key, &[pin("auth-a", 1, 1)], 10_000);
    assert_eq!(first_page, vec![e1]);

    // Late arrivals past the pin or from unpinned authorities must not leak through since().
    ledger
        .append("auth-a".into(), 1, 3, "obj-a3".into())
        .map_err(|err| format!("append a3 failed: {err:?}"))?;
    ledger
        .append("auth-c".into(), 1, 1, "obj-c1".into())
        .map_err(|err| format!("append c1 failed: {err:?}"))?;

    let (_, after_late) = ledger
        .since(&key, pinned_cursor.as_bytes(), 100)
        .map_err(|err| format!("since with pinned cursor failed: {err:?}"))?;
    assert!(after_late.is_empty());

    let (_, before_first) = ledger
        .before(&key, pinned_cursor.as_bytes(), 100)
        .map_err(|err| format!("before with pinned cursor failed: {err:?}"))?;
    assert!(before_first.is_empty());

    // Canonical frontier sorting: reversed pin order must produce byte-identical MAC'd cursors.
    let (cursor_ab, page_ab) =
        ledger.latest(&key, &[pin("auth-a", 1, 2), pin("auth-b", 1, 1)], 10_000);
    let (cursor_ba, page_ba) =
        ledger.latest(&key, &[pin("auth-b", 1, 1), pin("auth-a", 1, 2)], 10_000);
    assert_eq!(page_ab, page_ba);
    assert_eq!(page_ab.len(), 3);
    assert_eq!(cursor_ab.as_bytes(), cursor_ba.as_bytes());

    Ok(())
}

#[test]
fn offline_replay_duplicate_source_idempotency_and_u64_max_exhaustion_fail_closed()
-> Result<(), String> {
    let query = query_fp(0x66);
    let mut ledger = FeedLedger::new(
        "srv-1".into(),
        "tenant-a".into(),
        query,
        1,
        u64::MAX - 1,
    );

    let max_entry = ledger
        .append("auth-a".into(), 1, 1, "obj-max".into())
        .map_err(|err| format!("append at u64::MAX failed: {err:?}"))?;
    assert_eq!(max_entry.projection_seq, u64::MAX);
    assert_eq!(ledger.high_water(), u64::MAX);

    // Replaying the exact same source key at u64::MAX must remain idempotent without overflowing.
    let replayed = ledger
        .append("auth-a".into(), 1, 1, "obj-max".into())
        .map_err(|err| format!("idempotent replay at u64::MAX failed: {err:?}"))?;
    assert_eq!(replayed, max_entry);

    // Any distinct source key at u64::MAX must fail closed with SequenceExhausted.
    assert_eq!(
        ledger.append("auth-a".into(), 1, 2, "obj-overflow".into()),
        Err(LedgerError::SequenceExhausted)
    );
    assert_eq!(ledger.high_water(), u64::MAX);
    assert_eq!(ledger.entries().len(), 1);

    Ok(())
}
