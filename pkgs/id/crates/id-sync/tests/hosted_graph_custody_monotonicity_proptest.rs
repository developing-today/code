//! Property-based tests for `hosted_graph_sync::HostedGraphSyncCoordinator`
//! custody monotonicity, backup manifest tracking, P2P frontier acks, and
//! JSON persistence round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, TrackedItemKind};
use proptest::prelude::*;

fn state_rank(state: CustodyState) -> u8 {
    match state {
        CustodyState::Saved => 0,
        CustodyState::Pending => 1,
        CustodyState::Accepted => 2,
        CustodyState::RetainedUntil => 3,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Graph-event custody transitions are strictly monotonic (`Saved -> Pending
    /// -> Accepted -> RetainedUntil`), never downgrade on repeated local commits
    /// or queue calls, reject non-future or downgrading retention timestamps,
    /// and preserve P2P frontier sequence monotonicity.
    #[test]
    fn graph_event_custody_and_frontier_are_monotonic(
        item_suffix in 1u32..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        t0 in 1_000u64..100_000,
        seq1 in 1u64..10_000,
        seq2 in 1u64..10_000,
        delta1 in 1u64..50_000,
        delta2 in 1u64..50_000,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://hosted.example");
        let item_id = format!("evt-{item_suffix}");

        let rec_saved = coord.record_local_commit(&item_id, payload.clone(), t0);
        prop_assert_eq!(rec_saved.kind, TrackedItemKind::GraphEvent);
        prop_assert_eq!(rec_saved.state, CustodyState::Saved);
        prop_assert_eq!(rec_saved.wire_state(), "saved");
        prop_assert_eq!(coord.pending_count(), 1);

        // Cannot record retention before reaching Accepted.
        prop_assert_eq!(
            coord.record_retention_commitment(&item_id, "host-a", t0 + delta1, t0 + 1),
            None
        );

        let rec_pending = coord.queue_for_sync(&item_id, t0 + 1).unwrap();
        prop_assert_eq!(rec_pending.state, CustodyState::Pending);
        prop_assert_eq!(rec_pending.wire_state(), "pending");

        // Re-committing locally never downgrades Pending -> Saved.
        let rec_again = coord.record_local_commit(&item_id, payload, t0 + 2);
        prop_assert!(state_rank(rec_again.state) >= state_rank(CustodyState::Pending));

        // P2P frontier ack advances to Accepted and tracks max frontier seq.
        let rec_acc1 = coord
            .record_p2p_frontier_ack(&item_id, "peer-1", seq1, t0 + 3)
            .unwrap();
        prop_assert_eq!(rec_acc1.state, CustodyState::Accepted);
        prop_assert_eq!(coord.p2p_peer_frontiers().get("peer-1").copied(), Some(seq1));

        let rec_acc2 = coord
            .record_p2p_frontier_ack(&item_id, "peer-1", seq2, t0 + 4)
            .unwrap();
        prop_assert_eq!(rec_acc2.state, CustodyState::Accepted);
        prop_assert_eq!(
            coord.p2p_peer_frontiers().get("peer-1").copied(),
            Some(seq1.max(seq2))
        );

        // Non-future retention timestamp must be refused.
        prop_assert_eq!(
            coord.record_retention_commitment(&item_id, "host-a", t0 + 5, t0 + 5),
            None
        );

        // Wrong expected_kind must fail closed with zero mutation.
        let retain_1 = t0 + 10 + delta1;
        prop_assert_eq!(
            coord.record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::BackupManifest,
                "host-a",
                retain_1,
                t0 + 6,
            ),
            None
        );

        // Valid retention advances to RetainedUntil and clears outbox.
        let rec_ret1 = coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::GraphEvent,
                "host-a",
                retain_1,
                t0 + 6,
            )
            .unwrap();
        prop_assert_eq!(rec_ret1.state, CustodyState::RetainedUntil);
        prop_assert_eq!(rec_ret1.retained_until_ms, Some(retain_1));
        prop_assert_eq!(rec_ret1.wire_state(), "retained-until");
        prop_assert_eq!(coord.pending_count(), 0);

        // Extending retention works only when >= existing expiry.
        let retain_2 = t0 + 10 + delta2;
        let res2 = coord.record_retention_commitment(&item_id, "host-a", retain_2, t0 + 7);
        if retain_2 < retain_1 {
            prop_assert_eq!(res2, None);
            prop_assert_eq!(
                coord.custody_of(&item_id).unwrap().retained_until_ms,
                Some(retain_1)
            );
        } else {
            let rec_ret2 = res2.unwrap();
            prop_assert_eq!(rec_ret2.retained_until_ms, Some(retain_2));
        }

        // JSON serialization round-trip preserves full coordinator state.
        let json = serde_json::to_string(&coord).unwrap();
        let restored: HostedGraphSyncCoordinator = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(restored, coord);
    }

    /// Backup manifests are tracked by 32-byte digest, refuse GraphEvent-only
    /// operations (`queue_for_sync`, `record_p2p_frontier_ack`), advance cleanly
    /// via `mark_backup_manifest_accepted`, and keep `CustodySummary` totals exact.
    #[test]
    fn backup_manifest_lifecycle_and_summary_counts_stay_exact(
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        t0 in 1_000u64..100_000,
    ) {
        prop_assume!(digest_a != digest_b);
        let mut coord = HostedGraphSyncCoordinator::new("bind-backup", "https://hosted.example");

        let rec_a = coord.enqueue_backup_manifest(digest_a, t0);
        let rec_b = coord.enqueue_backup_manifest(digest_b, t0 + 1);
        prop_assert_eq!(rec_a.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(rec_a.state, CustodyState::Pending);
        prop_assert_eq!(rec_b.state, CustodyState::Pending);
        prop_assert_eq!(coord.pending_count(), 2);

        // GraphEvent-only methods fail closed on backup manifests.
        prop_assert_eq!(coord.queue_for_sync(&rec_a.item_id, t0 + 2), None);
        prop_assert_eq!(
            coord.record_p2p_frontier_ack(&rec_a.item_id, "peer-1", 5, t0 + 2),
            None
        );

        let accepted_a = coord
            .mark_backup_manifest_accepted(digest_a, "host-backup", t0 + 3)
            .unwrap();
        prop_assert_eq!(accepted_a.state, CustodyState::Accepted);
        prop_assert_eq!(coord.pending_count(), 1);
        prop_assert_eq!(
            coord.custody_of_manifest(&digest_a).unwrap().state,
            CustodyState::Accepted
        );

        let summary = coord.summary();
        prop_assert_eq!(summary.saved + summary.pending + summary.accepted + summary.retained_until, 2);
        prop_assert_eq!(summary.saved, 0);
        prop_assert_eq!(summary.pending, 1);
        prop_assert_eq!(summary.accepted, 1);
        prop_assert_eq!(summary.retained_until, 0);
        prop_assert_eq!(coord.all_custody().len(), 2);
    }
}
