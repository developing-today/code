//! Property-based tests for `graph_frontier` and `hosted_graph_sync`.
//!
//! Covers fail-closed `GraphFrontier` authorization on arbitrary malformed or
//! unknown identifiers, `HostedGraphSyncCoordinator` monotonic custody-state
//! progression, retention commitment boundaries, backup manifest kind
//! isolation, summary accounting, and JSON serde round-trip invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::custody::CustodyState;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, TrackedItemKind};
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn graph_frontier_fails_closed_on_malformed_or_unknown_ids(
        bad_origin in "[^0-9a-f]{1,32}|[0-9a-f]{0,63}|[0-9a-f]{65,80}",
        bad_group in "[a-zA-Z0-9_-]{0,40}",
        unknown_origin_bytes in any::<[u8; 32]>(),
        unknown_group_bytes in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));

        let mut hex_origin = String::with_capacity(64);
        let mut hex_group = String::with_capacity(64);
        for b in unknown_origin_bytes {
            use std::fmt::Write;
            let _ = write!(&mut hex_origin, "{b:02x}");
        }
        for b in unknown_group_bytes {
            use std::fmt::Write;
            let _ = write!(&mut hex_group, "{b:02x}");
        }
        prop_assert!(!frontier.is_authorized(&hex_origin, &hex_group));
    }

    #[test]
    fn hosted_graph_sync_custody_monotonicity_and_serde_roundtrip(
        binding_id in "[a-z0-9_-]{1,16}",
        item_id in "[a-f0-9]{8,32}",
        peer_id in "[a-z0-9_-]{1,16}",
        event_bytes in prop::collection::vec(any::<u8>(), 1..64),
        frontier_seq_a in 1u64..10_000u64,
        frontier_seq_b in 1u64..10_000u64,
        t0 in 1_000u64..100_000u64,
        retention_delta in 1u64..100_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new(binding_id.clone(), "https://hosted.example");
        prop_assert_eq!(coord.binding_id(), binding_id.as_str());
        prop_assert_eq!(coord.hosted_url(), "https://hosted.example");
        prop_assert_eq!(coord.pending_count(), 0);

        // Local commit starts at Saved.
        let saved = coord.record_local_commit(item_id.clone(), event_bytes.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(coord.pending_count(), 1);

        // Retention before Accepted must fail closed.
        prop_assert!(coord.record_retention_commitment(&item_id, "host-1", t0 + retention_delta, t0).is_none());

        // Queue advances Saved -> Pending.
        let pending = coord.queue_for_sync(&item_id, t0 + 1).unwrap();
        prop_assert_eq!(pending.state, CustodyState::Pending);
        prop_assert_eq!(pending.wire_state(), "pending");

        // P2P frontier ack advances Pending -> Accepted and tracks max frontier seq monotonically.
        let accepted = coord
            .record_p2p_frontier_ack(&item_id, peer_id.clone(), frontier_seq_a, t0 + 2)
            .unwrap();
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(accepted.wire_state(), "accepted");

        let _ = coord.record_p2p_frontier_ack(&item_id, peer_id.clone(), frontier_seq_b, t0 + 3);
        prop_assert_eq!(
            coord.p2p_peer_frontiers().get(&peer_id).copied(),
            Some(frontier_seq_a.max(frontier_seq_b))
        );

        // Non-future retention commitment fails closed.
        prop_assert!(coord.record_retention_commitment(&item_id, "host-1", t0 + 3, t0 + 3).is_none());

        // Future retention commitment advances Accepted -> RetainedUntil.
        let retained_until = t0 + 3 + retention_delta;
        let retained = coord
            .record_retention_commitment(&item_id, "host-1", retained_until, t0 + 3)
            .unwrap();
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.wire_state(), "retained-until");
        prop_assert_eq!(retained.retained_until_ms, Some(retained_until));

        // Idempotent replay of commit never downgrades RetainedUntil.
        let replayed = coord.record_local_commit(item_id.clone(), event_bytes, t0 + 4);
        prop_assert_eq!(replayed.state, CustodyState::RetainedUntil);
        // Production record_retention_commitment removes the item from the
        // outbox (hosted_graph_sync/mod.rs:420), so queue_for_sync afterwards
        // is a no-op None and the custody state stays RetainedUntil.
        prop_assert!(coord.queue_for_sync(&item_id, t0 + 5).is_none());
        prop_assert_eq!(
            coord.custody_of(&item_id).map(|r| r.state),
            Some(CustodyState::RetainedUntil)
        );

        // JSON serde round-trip preserves full coordinator state.
        let json = serde_json::to_string(&coord).unwrap();
        let decoded: HostedGraphSyncCoordinator = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, coord);
    }

    #[test]
    fn hosted_graph_sync_backup_manifest_kind_isolation_and_summary(
        digest in any::<[u8; 32]>(),
        now_ms in 1_000u64..100_000u64,
        retention_delta in 1u64..50_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-bkp", "https://backup.example");
        let rec = coord.enqueue_backup_manifest(digest, now_ms);
        prop_assert_eq!(rec.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(rec.state, CustodyState::Pending);
        prop_assert_eq!(coord.pending_count(), 1);

        // GraphEvent-only transitions fail closed on BackupManifest items.
        prop_assert!(coord.queue_for_sync(&rec.item_id, now_ms + 1).is_none());
        prop_assert!(coord.record_p2p_frontier_ack(&rec.item_id, "peer-x", 1, now_ms + 1).is_none());

        // Accepting backup manifest clears it from the outbox.
        let accepted = coord
            .mark_backup_manifest_accepted(digest, "vault-1", now_ms + 2)
            .unwrap();
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(coord.pending_count(), 0);

        // Wrong expected_kind fails closed; matching BackupManifest succeeds.
        prop_assert!(
            coord
                .record_retention_commitment_for_kind(
                    &rec.item_id,
                    TrackedItemKind::GraphEvent,
                    "vault-1",
                    now_ms + 2 + retention_delta,
                    now_ms + 2,
                )
                .is_none()
        );
        let retained = coord
            .record_retention_commitment_for_kind(
                &rec.item_id,
                TrackedItemKind::BackupManifest,
                "vault-1",
                now_ms + 2 + retention_delta,
                now_ms + 2,
            )
            .unwrap();
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);

        let summary = coord.summary();
        prop_assert_eq!(
            summary.saved + summary.pending + summary.accepted + summary.retained_until,
            coord.all_custody().len()
        );
        prop_assert_eq!(summary.retained_until, 1);
        prop_assert_eq!(summary.outbox_len, 0);
    }
}
