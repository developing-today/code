//! Prove a lagged replication feed fails fast and a fresh snapshot reconnects.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "common/replication_chaos.rs"]
mod common;

use common::ChaosHarness;

/// Oracle: Tokio's bounded broadcast reports skipped durable updates; the
/// current replica cursor and bytes remain unchanged until a fresh snapshot
/// reaches terminal commit, after which both replicas equal the source.
#[tokio::test]
async fn lagged_receiver_terminates_and_snapshot_reconnect_catches_up() {
    let mut harness = ChaosHarness::new("replication-lag-reconnect")
        .await
        .unwrap();
    let initial = harness.observations().last().unwrap().clone();
    let committed_cursor = initial.replicas[0].committed_cursor;
    let committed_journal = initial.replicas[0].committed_journal.clone();
    assert_eq!(committed_cursor, initial.replicas[1].committed_cursor);

    // Hold the source subscriber idle beyond the bounded feed capacity. The
    // append call is the sender/session's next receive and must fail with the
    // exact skipped-update count instead of continuing with a silent gap.
    harness.advance_without_consuming(300).await.unwrap();
    let error = harness.append_chat("detect-overrun").await.unwrap_err();
    let error = format!("{error:#}");
    assert!(
        error.contains("replication feed lagged by")
            && error.contains("durable updates; snapshot reset required"),
        "lag must terminate the session with a named skipped-update result: {error}"
    );

    let lagged = harness.observations().last().unwrap();
    assert_eq!(lagged.replicas[0].committed_cursor, committed_cursor);
    assert_eq!(lagged.replicas[0].committed_journal, committed_journal);
    assert_eq!(lagged.replicas[1].committed_cursor, committed_cursor);
    assert_eq!(lagged.replicas[1].committed_journal, committed_journal);

    harness.resync_snapshot(0).await.unwrap();
    harness.resync_snapshot(1).await.unwrap();
    let caught_up = harness.observations().last().unwrap();
    assert_eq!(
        caught_up.replicas[0].committed_cursor,
        caught_up.replicas[1].committed_cursor
    );
    assert_eq!(
        caught_up.replicas[0].committed_journal,
        caught_up.source_journal
    );
    assert_eq!(
        caught_up.replicas[1].committed_journal,
        caught_up.source_journal
    );
    assert_eq!(
        harness.restored_state_hash(0).await.unwrap(),
        harness.restored_state_hash(1).await.unwrap(),
        "fresh terminal snapshots restore replicas to the same source state"
    );
}
