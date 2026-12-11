//! Shared deterministic replication harness acceptance test.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "common/replication_chaos.rs"]
mod common;

use common::ChaosHarness;

/// Oracle: exact committed journal bytes and cursors must match at a terminal
/// commit; the canonical restored-state hash covers journal bytes/cursor,
/// WorldCore sequence and records, participant list, restored presence map,
/// and the active program replay result. A source chat return is the local
/// Sync acknowledgement; it cannot advance a replica until that link receives
/// a terminal frame.
#[tokio::test]
async fn snapshot_tail_cuts_distinguish_writer_ack_from_replica_commit() {
    let mut harness = ChaosHarness::new("replication-chaos-harness")
        .await
        .unwrap();
    let initial = harness.observations().last().unwrap().clone();
    let initial_cursor = initial.replicas[0].committed_cursor;
    assert!(
        initial_cursor.is_some(),
        "snapshot terminal commits on replica 0"
    );
    assert_eq!(initial_cursor, initial.replicas[1].committed_cursor);
    assert_eq!(
        initial.replicas[0].committed_journal,
        initial.replicas[1].committed_journal
    );

    harness.pause(0).unwrap();
    harness.partition(1).unwrap();
    let acknowledged = harness
        .append_chat("sync-ack-before-replication")
        .await
        .unwrap();
    let after_ack = harness.observations().last().unwrap().clone();
    assert_eq!(after_ack.source_ack_sequence, acknowledged);
    assert_eq!(harness.source_ack_sequence(), acknowledged);
    assert!(after_ack.source_cursor.ordinal > initial_cursor.unwrap().ordinal);
    assert_eq!(after_ack.replicas[0].committed_cursor, initial_cursor);
    assert_eq!(
        after_ack.replicas[0].queued_frames, 2,
        "paused link retains the ordered tail/terminal batch"
    );
    assert_eq!(
        after_ack.replicas[1].committed_cursor, initial_cursor,
        "partitioned replica retains its last terminal cursor"
    );

    harness.resume(0).unwrap();
    let after_resume = harness.observations().last().unwrap().clone();
    assert_eq!(
        after_resume.replicas[0].committed_cursor,
        Some(after_ack.source_cursor)
    );
    assert_eq!(
        after_resume.replicas[0].committed_journal,
        after_resume.source_journal
    );

    harness.withhold_terminal(0, true).unwrap();
    let second_ack = harness.append_chat("withheld-terminal").await.unwrap();
    let staged = harness.observations().last().unwrap();
    assert_eq!(staged.source_ack_sequence, second_ack);
    assert_eq!(
        staged.replicas[0].committed_cursor,
        after_resume.replicas[0].committed_cursor
    );
    assert!(
        staged.replicas[0].session_active,
        "receiver keeps the incomplete session staged"
    );
    assert_eq!(staged.replicas[0].staged_frames, 1);
    assert!(staged.replicas[0].staged_bytes > 0);

    harness.restart_receiver(0).unwrap();
    let restarted = harness.observations().last().unwrap();
    assert!(
        !restarted.replicas[0].session_active,
        "restart discards only uncommitted staging"
    );
    assert_eq!(
        restarted.replicas[0].committed_cursor,
        after_resume.replicas[0].committed_cursor
    );
    assert_eq!(
        restarted.replicas[0].committed_journal,
        after_resume.replicas[0].committed_journal
    );

    harness.withhold_terminal(0, false).unwrap();
    harness.drop_next_frame(1).unwrap();
    harness.unpartition(1).unwrap();
    assert!(
        harness.resync_snapshot(1).await.is_err(),
        "dropping only the snapshot leaves a terminal that must be refused"
    );
    assert_eq!(
        harness.observations().last().unwrap().replicas[1].committed_cursor,
        initial_cursor,
        "a dropped first frame cannot advance the old cursor"
    );
    harness.resync_snapshot(1).await.unwrap();
    harness.resync_snapshot(0).await.unwrap();

    let complete = harness.observations().last().unwrap();
    assert_eq!(
        complete.replicas[0].committed_cursor,
        complete.replicas[1].committed_cursor
    );
    assert_eq!(
        complete.replicas[0].committed_journal,
        complete.source_journal
    );
    assert_eq!(
        complete.replicas[1].committed_journal,
        complete.source_journal
    );
    assert_eq!(
        harness.restored_state_hash(0).await.unwrap(),
        harness.restored_state_hash(1).await.unwrap(),
        "both replicas restore the same records, participants/presence, replay result, journal, and cursor"
    );
    let actions: Vec<_> = harness
        .observations()
        .iter()
        .map(|observation| observation.action)
        .collect();
    for expected in [
        "pause",
        "partition",
        "writer-sync-ack-and-tail-delivery",
        "resume",
        "withhold-terminal",
        "restart-receiver",
        "drop-next-frame",
        "unpartition",
        "reconnect-snapshot",
    ] {
        assert!(
            actions.contains(&expected),
            "missing action report {expected}"
        );
    }
}
