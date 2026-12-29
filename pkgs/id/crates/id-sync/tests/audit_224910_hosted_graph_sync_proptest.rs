//! Property-based tests for `id_sync::hosted_graph_sync`.
//!
//! Covers monotonic `CustodyState` progression (`Saved < Pending < Accepted < RetainedUntil`),
//! fail-closed P2P frontier acknowledgements, backup manifest custody tracking,
//! fail-closed retention commitments (including kind-checked commitments and expiry
//! downgrade rejection), `CustodySummary` accounting, and `CustodyRecord` JSON wire
//! round-trips.
//!
//! # ABI Boundary Note
//!
//! Host-side Rust property tests exercising `id_sync::hosted_graph_sync`
//! (`CustodyState`, `CustodyRecord`, `HostedGraphSyncCoordinator`,
//! `SyncDirection`, `TrackedItemKind`) strictly above the Roc host ABI
//! defined in `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`. No C/Wasm FFI symbols or Roc
//! platform bindings are declared or crossed here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{
    CustodyRecord, HostedGraphSyncCoordinator, SyncDirection, TrackedItemKind,
};
use proptest::prelude::*;

fn custody_rank(state: CustodyState) -> u8 {
    match state {
        CustodyState::Saved => 0,
        CustodyState::Pending => 1,
        CustodyState::Accepted => 2,
        CustodyState::RetainedUntil => 3,
    }
}

fn arb_custody_state() -> impl Strategy<Value = CustodyState> {
    prop_oneof![
        Just(CustodyState::Saved),
        Just(CustodyState::Pending),
        Just(CustodyState::Accepted),
        Just(CustodyState::RetainedUntil),
    ]
}

fn arb_tracked_kind() -> impl Strategy<Value = TrackedItemKind> {
    prop_oneof![
        Just(TrackedItemKind::GraphEvent),
        Just(TrackedItemKind::BackupManifest),
    ]
}

proptest! {
    #[test]
    fn custody_record_json_roundtrip_preserves_exact_wire_state(
        item_id in "[a-zA-Z0-9_-]{1,32}",
        kind in arb_tracked_kind(),
        state in arb_custody_state(),
        retained_until_ms in prop::option::of(any::<u64>()),
        peer_or_host in prop::option::of("[a-zA-Z0-9.:/_-]{1,32}"),
        updated_at_ms in any::<u64>(),
        last_refusal in prop::option::of("[a-zA-Z0-9 _-]{1,32}")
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
        let expected_wire = match state {
            CustodyState::Saved => "saved",
            CustodyState::Pending => "pending",
            CustodyState::Accepted => "accepted",
            CustodyState::RetainedUntil => "retained-until",
        };
        prop_assert_eq!(record.wire_state(), expected_wire);

        let json = serde_json::to_string(&record).expect("CustodyRecord serializes");
        prop_assert!(json.contains(expected_wire));
        let decoded: CustodyRecord =
            serde_json::from_str(&json).expect("CustodyRecord deserializes");
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn sync_direction_and_tracked_kind_json_roundtrip(
        direction in prop_oneof![
            Just(SyncDirection::Push),
            Just(SyncDirection::Pull),
            Just(SyncDirection::Both),
        ],
        kind in arb_tracked_kind()
    ) {
        let d_json = serde_json::to_string(&direction).expect("SyncDirection serializes");
        let d_back: SyncDirection =
            serde_json::from_str(&d_json).expect("SyncDirection deserializes");
        prop_assert_eq!(d_back, direction);

        let k_json = serde_json::to_string(&kind).expect("TrackedItemKind serializes");
        let k_back: TrackedItemKind =
            serde_json::from_str(&k_json).expect("TrackedItemKind deserializes");
        prop_assert_eq!(k_back, kind);
    }

    #[test]
    fn graph_event_lifecycle_is_monotonic_and_never_downgrades(
        binding in "[a-z0-9_-]{1,20}",
        url in "https://[a-z0-9.-]{1,20}/bridge",
        item_id in "[a-zA-Z0-9_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..64),
        peer in "[a-z0-9_-]{1,16}",
        seq1 in 1u64..1000,
        seq2 in 1u64..1000,
        t0 in 1u64..10_000,
        delta1 in 1u64..10_000,
        delta2 in 1u64..10_000
    ) {
        let mut coord = HostedGraphSyncCoordinator::new(binding.clone(), url.clone());
        prop_assert_eq!(coord.binding_id(), binding.as_str());
        prop_assert_eq!(coord.hosted_url(), url.as_str());
        prop_assert_eq!(coord.last_sync_at_ms(), None);

        let r_saved = coord.record_local_commit(item_id.clone(), payload.clone(), t0);
        prop_assert_eq!(r_saved.state, CustodyState::Saved);
        prop_assert_eq!(r_saved.kind, TrackedItemKind::GraphEvent);

        // Retention fails closed before Accepted.
        prop_assert!(coord.record_retention_commitment(&item_id, "host-a", t0 + delta1, t0).is_none());

        let r_pending = coord
            .queue_for_sync(&item_id, t0 + 1)
            .expect("saved item queues");
        prop_assert_eq!(r_pending.state, CustodyState::Pending);
        prop_assert!(custody_rank(r_pending.state) > custody_rank(r_saved.state));
        prop_assert_eq!(coord.pending_count(), 1);

        // Re-committing an existing item never downgrades Pending back to Saved.
        let r_recommit = coord.record_local_commit(item_id.clone(), payload, t0 + 2);
        prop_assert_eq!(r_recommit.state, CustodyState::Pending);

        // P2P frontier ack advances to Accepted and tracks max frontier sequence per peer.
        let r_acc1 = coord
            .record_p2p_frontier_ack(&item_id, peer.clone(), seq1, t0 + 3)
            .expect("graph event accepts p2p ack");
        prop_assert_eq!(r_acc1.state, CustodyState::Accepted);

        let r_acc2 = coord
            .record_p2p_frontier_ack(&item_id, peer.clone(), seq2, t0 + 4)
            .expect("second p2p ack succeeds");
        prop_assert_eq!(r_acc2.state, CustodyState::Accepted);
        prop_assert_eq!(coord.p2p_peer_frontiers().get(&peer).copied(), Some(seq1.max(seq2)));

        // Non-future retention fails closed.
        let now = t0 + 10;
        prop_assert!(coord.record_retention_commitment(&item_id, "host-a", now, now).is_none());
        prop_assert!(coord.record_retention_commitment(&item_id, "host-a", now - 1, now).is_none());

        // Kind-mismatched retention fails closed without mutating state.
        let exp1 = now + delta1;
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::BackupManifest,
                "host-a",
                exp1,
                now,
            )
            .is_none());
        prop_assert_eq!(
            coord.custody_of(&item_id).map(|r| r.state),
            Some(CustodyState::Accepted)
        );

        // Matching kind advances to RetainedUntil.
        let r_ret = coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::GraphEvent,
                "host-a",
                exp1,
                now,
            )
            .expect("matching kind records retention");
        prop_assert_eq!(r_ret.state, CustodyState::RetainedUntil);
        prop_assert_eq!(r_ret.retained_until_ms, Some(exp1));
        prop_assert_eq!(coord.pending_count(), 0);

        // Downgrading retention expiry fails closed; extending succeeds.
        if exp1 > now + 1 {
            prop_assert!(coord
                .record_retention_commitment(&item_id, "host-a", exp1 - 1, now)
                .is_none());
        }
        let exp2 = exp1 + delta2;
        let r_ext = coord
            .record_retention_commitment(&item_id, "host-b", exp2, now + 1)
            .expect("extending retention succeeds");
        prop_assert_eq!(r_ext.retained_until_ms, Some(exp2));
        prop_assert_eq!(r_ext.state, CustodyState::RetainedUntil);

        let summary = coord.summary();
        prop_assert_eq!(summary.saved, 0);
        prop_assert_eq!(summary.pending, 0);
        prop_assert_eq!(summary.accepted, 0);
        prop_assert_eq!(summary.retained_until, 1);
        prop_assert_eq!(summary.refused, 0);
        prop_assert_eq!(summary.outbox_len, 0);
    }

    #[test]
    fn backup_manifest_rejects_p2p_ack_and_enforces_kind_isolation(
        digest in prop::array::uniform32(any::<u8>()),
        now_ms in 1u64..100_000,
        extra_ms in 1u64..100_000,
        host in "[a-z0-9.-]{1,24}"
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://host.example/api");
        let queued = coord.enqueue_backup_manifest(digest, now_ms);
        prop_assert_eq!(queued.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(queued.state, CustodyState::Pending);
        prop_assert_eq!(coord.pending_count(), 1);
        prop_assert_eq!(
            coord.custody_of_manifest(&digest).map(|r| r.state),
            Some(CustodyState::Pending)
        );

        // P2P frontier ack must fail closed on BackupManifest items.
        prop_assert!(coord
            .record_p2p_frontier_ack(&queued.item_id, "peer-1", 42, now_ms + 1)
            .is_none());
        prop_assert!(coord.p2p_peer_frontiers().is_empty());

        // Host acceptance transitions Pending -> Accepted and drains outbox.
        let accepted = coord
            .mark_backup_manifest_accepted(digest, host.clone(), now_ms + 2)
            .expect("manifest acceptance succeeds");
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(coord.pending_count(), 0);

        // GraphEvent-typed retention fails closed on a BackupManifest.
        let expiry = now_ms + 10 + extra_ms;
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &queued.item_id,
                TrackedItemKind::GraphEvent,
                host.clone(),
                expiry,
                now_ms + 10,
            )
            .is_none());

        // BackupManifest-typed retention succeeds.
        let retained = coord
            .record_retention_commitment_for_kind(
                &queued.item_id,
                TrackedItemKind::BackupManifest,
                host,
                expiry,
                now_ms + 10,
            )
            .expect("manifest retention succeeds");
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.retained_until_ms, Some(expiry));
    }

    #[test]
    fn unknown_item_operations_fail_closed_with_zero_mutation(
        unknown_id in "[a-zA-Z0-9_-]{1,24}",
        digest in prop::array::uniform32(any::<u8>()),
        now_ms in 1u64..100_000
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-0", "https://host.example/api");
        prop_assert!(coord.queue_for_sync(&unknown_id, now_ms).is_none());
        prop_assert!(coord.record_p2p_frontier_ack(&unknown_id, "peer-x", 1, now_ms).is_none());
        prop_assert!(coord.mark_backup_manifest_accepted(digest, "host-x", now_ms).is_none());
        prop_assert!(coord
            .record_retention_commitment(&unknown_id, "host-x", now_ms + 100, now_ms)
            .is_none());
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &unknown_id,
                TrackedItemKind::GraphEvent,
                "host-x",
                now_ms + 100,
                now_ms,
            )
            .is_none());
        prop_assert_eq!(coord.pending_count(), 0);
        prop_assert!(coord.all_custody().is_empty());
    }
}
