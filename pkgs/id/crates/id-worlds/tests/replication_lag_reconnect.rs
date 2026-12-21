//! Prove a lagged replication feed fails fast and a fresh snapshot reconnects.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "common/replication_chaos.rs"]
mod common;

use common::ChaosHarness;
use std::time::Instant;

/// Oracle: Tokio's bounded broadcast reports skipped durable updates; the slow
/// receiver exposes only its last terminal commit while a healthy peer advances.
/// A fresh snapshot terminal restores exact source bytes, cursor and state hash.
#[tokio::test]
async fn lagged_receiver_terminates_and_snapshot_reconnect_catches_up() {
    let mut harness = ChaosHarness::new("replication-lag-reconnect")
        .await
        .unwrap();
    let initial = harness.observations().last().unwrap().clone();
    let committed_cursor = initial.replicas[0].committed_cursor;
    let committed_journal = initial.replicas[0].committed_journal.clone();
    harness.add_lag_fixture_participants().await.unwrap();

    // First leave an uncommitted tail: lag must discard it, not expose it.
    harness.withhold_terminal(0, true).unwrap();
    harness.append_chat("staged-before-lag").await.unwrap();
    let staged = harness.observations().last().unwrap();
    assert!(staged.replicas[0].staged_bytes > 0);
    assert_eq!(staged.replicas[0].committed_journal, committed_journal);

    let error = harness.overrun_receiver(0, 300).await.unwrap_err();
    let error = format!("{error:#}");
    let skipped: u64 = error
        .strip_prefix("replication subscriber fell behind by ")
        .and_then(|s| s.strip_suffix(" durable updates; reconnect for a fresh snapshot"))
        .unwrap_or_else(|| panic!("explicit skipped-update error, received: {error}"))
        .parse()
        .unwrap();
    assert!(skipped > 0);
    let lagged = harness.observations().last().unwrap();
    assert_eq!(lagged.action, "lagged-session-aborted");
    assert_eq!(lagged.replicas[0].committed_cursor, committed_cursor);
    assert_eq!(lagged.replicas[0].committed_journal, committed_journal);
    assert!(!lagged.replicas[0].session_active);
    assert_eq!(lagged.replicas[0].staged_bytes, 0);
    assert_eq!(lagged.replicas[0].staged_frames, 0);
    assert_ne!(lagged.replicas[1].committed_cursor, committed_cursor);
    assert_eq!(
        lagged.replicas[1].committed_cursor,
        Some(lagged.source_cursor)
    );
    assert_eq!(lagged.replicas[1].committed_journal, lagged.source_journal);
    let source_state_hash = harness.durable_state_hash(1).unwrap();

    // Queue snapshot + terminal separately from delivery. Until terminal is
    // delivered, the old committed bytes/cursor remain externally visible.
    let catch_up_started = Instant::now();
    harness.unpartition(0).unwrap();
    harness.withhold_terminal(0, false).unwrap();
    harness.pause(0).unwrap();
    harness.resync_snapshot(0).await.unwrap();
    let pending = harness.observations().last().unwrap();
    assert_eq!(pending.replicas[0].committed_cursor, committed_cursor);
    assert_eq!(pending.replicas[0].committed_journal, committed_journal);
    assert_eq!(pending.replicas[0].queued_frames, 2);
    harness.resume(0).unwrap();
    let catch_up_elapsed = catch_up_started.elapsed();
    let caught_up = harness.observations().last().unwrap();
    for replica in &caught_up.replicas {
        assert_eq!(replica.committed_cursor, Some(caught_up.source_cursor));
        assert_eq!(replica.committed_journal, caught_up.source_journal);
    }
    assert_eq!(harness.durable_state_hash(0).unwrap(), source_state_hash);

    // Existing harness/production limits remain in force; elapsed is diagnostic,
    // deliberately not a production duration/throughput SLO.
    for observation in harness.observations() {
        for replica in &observation.replicas {
            assert!(replica.queued_frames <= 16);
            assert!(replica.staged_bytes <= 64 * 1024 * 1024);
        }
    }
    eprintln!(
        "skipped_updates={skipped} reconnect_count=1 catch_up_elapsed={catch_up_elapsed:?} source_cursor={:?} replica_cursors={:?} state_hash={source_state_hash:?}",
        caught_up.source_cursor,
        caught_up
            .replicas
            .iter()
            .map(|r| r.committed_cursor)
            .collect::<Vec<_>>()
    );
}
