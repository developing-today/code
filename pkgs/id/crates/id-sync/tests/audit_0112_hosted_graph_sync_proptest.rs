//! Property-based audit suite for `id_sync::hosted_graph_sync` (#4406, #25105).
//!
//! Covers custody state-machine monotonicity (`Saved -> Pending -> Accepted -> RetainedUntil`),
//! idempotent local commits and backup manifest enqueues, monotonic P2P peer frontier
//! tracking, fail-closed retention-commitment guards (non-future expiry, pre-Accepted
//! items, expiry downgrades, kind mismatches), `CustodySummary` conservation laws, and
//! JSON wire-state round-trips and rejection of invalid wire strings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{
    CustodyRecord, CustodySummary, HostedGraphSyncCoordinator, SyncDirection, SyncOutcome,
    TrackedItemKind,
};
use proptest::prelude::*;

fn arb_custody_state() -> impl Strategy<Value = CustodyState> {
    prop_oneof![
        Just(CustodyState::Saved),
        Just(CustodyState::Pending),
        Just(CustodyState::Accepted),
        Just(CustodyState::RetainedUntil),
    ]
}

fn arb_kind() -> impl Strategy<Value = TrackedItemKind> {
    prop_oneof![
        Just(TrackedItemKind::GraphEvent),
        Just(TrackedItemKind::BackupManifest),
    ]
}

proptest! {
    #[test]
    fn graph_event_custody_lifecycle_is_monotonic_and_never_downgrades(
        item_id in "[0-9a-f]{8,32}",
        peer_id in "[a-z0-9_-]{1,20}",
        host in "[a-z0-9.-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 1..64),
        t0 in 1_u64..=10_000_u64,
        seq_a in 1_u64..=10_000_u64,
        seq_b in 1_u64..=10_000_u64,
        ret_span in 10_u64..=100_000_u64,
        ret_ext in 1_u64..=100_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("tenant-1", "https://bridge.example");
        prop_assert_eq!(coord.binding_id(), "tenant-1");
        prop_assert_eq!(coord.hosted_url(), "https://bridge.example");
        prop_assert_eq!(coord.last_sync_at_ms(), None);

        // 1. Local commit starts at Saved and stages outbox item.
        let saved = coord.record_local_commit(item_id.clone(), payload.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(saved.kind, TrackedItemKind::GraphEvent);
        prop_assert_eq!(coord.pending_count(), 1);

        // Retention before Accepted must fail closed.
        prop_assert!(coord
            .record_retention_commitment(&item_id, host.clone(), t0 + ret_span, t0)
            .is_none());

        // 2. Queue advances Saved -> Pending.
        let pending = coord.queue_for_sync(&item_id, t0 + 1).unwrap();
        prop_assert_eq!(pending.state, CustodyState::Pending);
        prop_assert_eq!(pending.wire_state(), "pending");

        // Re-recording local commit never downgrades Pending -> Saved.
        let idempotent_commit = coord.record_local_commit(item_id.clone(), payload, t0 + 2);
        prop_assert_eq!(idempotent_commit.state, CustodyState::Pending);

        // 3. P2P frontier ack advances Pending -> Accepted and tracks max frontier seq.
        let acc = coord
            .record_p2p_frontier_ack(&item_id, peer_id.clone(), seq_a, t0 + 3)
            .unwrap();
        prop_assert_eq!(acc.state, CustodyState::Accepted);
        prop_assert_eq!(acc.wire_state(), "accepted");

        let _ = coord
            .record_p2p_frontier_ack(&item_id, peer_id.clone(), seq_b, t0 + 4)
            .unwrap();
        prop_assert_eq!(
            coord.p2p_peer_frontiers().get(&peer_id).copied(),
            Some(seq_a.max(seq_b))
        );

        // Non-future retention expiry must fail closed.
        prop_assert!(coord
            .record_retention_commitment(&item_id, host.clone(), t0 + 5, t0 + 5)
            .is_none());
        prop_assert!(coord
            .record_retention_commitment(&item_id, host.clone(), t0 + 4, t0 + 5)
            .is_none());

        // Wrong expected_kind must fail closed with zero state mutation.
        let ret_until = t0 + 5 + ret_span;
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::BackupManifest,
                host.clone(),
                ret_until,
                t0 + 5,
            )
            .is_none());
        prop_assert_eq!(coord.custody_of(&item_id).unwrap().state, CustodyState::Accepted);

        // 4. Valid retention advances Accepted -> RetainedUntil and clears outbox.
        let retained = coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::GraphEvent,
                host.clone(),
                ret_until,
                t0 + 5,
            )
            .unwrap();
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.wire_state(), "retained-until");
        prop_assert_eq!(retained.retained_until_ms, Some(ret_until));
        prop_assert_eq!(coord.pending_count(), 0);

        // Downgrading retention expiry must fail closed.
        prop_assert!(coord
            .record_retention_commitment(&item_id, host.clone(), ret_until - 1, t0 + 5)
            .is_none());

        // Extending retention expiry strictly forward must succeed.
        let extended_until = ret_until + ret_ext;
        let extended = coord
            .record_retention_commitment(&item_id, host, extended_until, t0 + 6)
            .unwrap();
        prop_assert_eq!(extended.retained_until_ms, Some(extended_until));
    }

    #[test]
    fn backup_manifest_lifecycle_and_kind_isolation_fail_closed(
        digest in any::<[u8; 32]>(),
        host in "[a-z0-9.-]{1,24}",
        t0 in 1_u64..=10_000_u64,
        ret_span in 10_u64..=100_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("tenant-2", "https://bridge.example");
        let rec = coord.enqueue_backup_manifest(digest, t0);
        prop_assert_eq!(rec.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(rec.state, CustodyState::Pending);
        prop_assert_eq!(coord.pending_count(), 1);
        prop_assert_eq!(coord.custody_of_manifest(&digest), Some(&rec));

        // GraphEvent-only operations must fail closed on a BackupManifest item.
        prop_assert!(coord.queue_for_sync(&rec.item_id, t0 + 1).is_none());
        prop_assert!(coord
            .record_p2p_frontier_ack(&rec.item_id, "peer-1", 1, t0 + 1)
            .is_none());

        // Accept manifest removes it from outbox.
        let accepted = coord
            .mark_backup_manifest_accepted(digest, host.clone(), t0 + 2)
            .unwrap();
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(coord.pending_count(), 0);

        // Advance to RetainedUntil via kind-checked API.
        let ret_until = t0 + 3 + ret_span;
        let retained = coord
            .record_retention_commitment_for_kind(
                &rec.item_id,
                TrackedItemKind::BackupManifest,
                host.clone(),
                ret_until,
                t0 + 3,
            )
            .unwrap();
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);

        // Re-marking manifest accepted must never downgrade RetainedUntil.
        let after_reaccept = coord
            .mark_backup_manifest_accepted(digest, host, t0 + 4)
            .unwrap();
        prop_assert_eq!(after_reaccept.state, CustodyState::RetainedUntil);
        prop_assert_eq!(after_reaccept.retained_until_ms, Some(ret_until));
    }

    #[test]
    fn custody_summary_conserves_total_tracked_records(
        n_saved in 0_usize..=5_usize,
        n_pending in 0_usize..=5_usize,
        n_accepted in 0_usize..=5_usize,
        n_retained in 0_usize..=5_usize,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("tenant-sum", "https://bridge.example");
        for i in 0..n_saved {
            coord.record_local_commit(format!("saved-{i}"), vec![1], 10);
        }
        for i in 0..n_pending {
            coord.commit_and_queue(format!("pending-{i}"), vec![2], 10);
        }
        for i in 0..n_accepted {
            let id = format!("accepted-{i}");
            coord.commit_and_queue(id.clone(), vec![3], 10);
            coord.record_p2p_frontier_ack(&id, "peer-a", (i as u64) + 1, 20).unwrap();
        }
        for i in 0..n_retained {
            let id = format!("retained-{i}");
            coord.commit_and_queue(id.clone(), vec![4], 10);
            coord.record_p2p_frontier_ack(&id, "peer-a", 100, 20).unwrap();
            coord.record_retention_commitment(&id, "host-a", 5_000, 30).unwrap();
        }

        let summary: CustodySummary = coord.summary();
        let total = summary.saved + summary.pending + summary.accepted + summary.retained_until;
        prop_assert_eq!(summary.saved, n_saved);
        prop_assert_eq!(summary.pending, n_pending);
        prop_assert_eq!(summary.accepted, n_accepted);
        prop_assert_eq!(summary.retained_until, n_retained);
        prop_assert_eq!(total, coord.all_custody().len());
        prop_assert_eq!(summary.outbox_len, coord.pending_count());
    }

    #[test]
    fn custody_record_json_round_trip_preserves_wire_state(
        item_id in "[0-9a-f]{1,32}",
        kind in arb_kind(),
        state in arb_custody_state(),
        retained_until_ms in prop::option::of(any::<u64>()),
        peer_or_host in prop::option::of("[a-z0-9.-]{1,20}"),
        updated_at_ms in any::<u64>(),
        last_refusal in prop::option::of("[a-z0-9_: -]{1,32}"),
    ) {
        let record = CustodyRecord {
            item_id,
            kind,
            state,
            retained_until_ms,
            peer_or_host,
            updated_at_ms,
            last_refusal,
        };
        let json = serde_json::to_vec(&record).unwrap();
        let decoded: CustodyRecord = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&decoded, &record);
        prop_assert_eq!(decoded.wire_state(), state.as_wire());
    }
}

#[test]
fn custody_record_rejects_invalid_wire_state_and_enums_round_trip() {
    let bad_json = serde_json::json!({
        "item_id": "abc",
        "kind": "graph_event",
        "state": "not-a-valid-custody-state",
        "retained_until_ms": null,
        "peer_or_host": null,
        "updated_at_ms": 1,
        "last_refusal": null
    });
    assert!(serde_json::from_value::<CustodyRecord>(bad_json).is_err());

    for dir in [
        SyncDirection::Push,
        SyncDirection::Pull,
        SyncDirection::Both,
    ] {
        let wire = serde_json::to_vec(&dir).unwrap();
        let back: SyncDirection = serde_json::from_slice(&wire).unwrap();
        assert_eq!(back, dir);
    }

    let outcome = SyncOutcome {
        pushed_events: 2,
        pulled_events: 1,
        accepted: 2,
        duplicate: 0,
        refused: Vec::new(),
        pending_remaining: 0,
        offline_deferred: false,
        hosted_heads: Vec::new(),
        custody_records: Vec::new(),
    };
    let wire = serde_json::to_vec(&outcome).unwrap();
    let back: SyncOutcome = serde_json::from_slice(&wire).unwrap();
    assert_eq!(back, outcome);
}
