//! Property-based tests for `id_sync::hosted_graph_sync` covering verbatim
//! `CustodyState` progression, idempotency, non-downgrade monotonicity,
//! backup manifest lifecycle, fail-closed retention commitments, and JSON
//! wire serialization (Refs #4406, Refs #20785).

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{
    CustodyRecord, HostedGraphSyncCoordinator, TrackedItemKind,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn local_commit_and_queue_progression_is_monotonic_and_idempotent(
        item_id in "[a-f0-9]{8,32}",
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        t0 in 1_u64..100_000_u64,
        dt1 in 0_u64..10_000_u64,
        dt2 in 0_u64..10_000_u64,
    ) {
        let t1 = t0.saturating_add(dt1);
        let t2 = t1.saturating_add(dt2);
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://bridge.example");
        prop_assert_eq!(coord.binding_id(), "bind-1");
        prop_assert_eq!(coord.hosted_url(), "https://bridge.example");
        prop_assert_eq!(coord.last_sync_at_ms(), None);
        prop_assert!(coord.hosted_heads().is_empty());

        let saved = coord.record_local_commit(item_id.clone(), bytes.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(saved.kind, TrackedItemKind::GraphEvent);

        // Repeating record_local_commit returns the existing record unchanged.
        let saved_again = coord.record_local_commit(item_id.clone(), bytes.clone(), t1);
        prop_assert_eq!(&saved_again, &saved);

        let queued = match coord.queue_for_sync(&item_id, t1) {
            Some(rec) => rec,
            None => {
                prop_assert!(false, "queue_for_sync unexpectedly returned None");
                unreachable!()
            }
        };
        prop_assert_eq!(queued.state, CustodyState::Pending);
        prop_assert_eq!(queued.wire_state(), "pending");

        // Re-committing never downgrades Pending back to Saved.
        let after_recommit = coord.record_local_commit(item_id, bytes, t2);
        prop_assert_eq!(after_recommit.state, CustodyState::Pending);
    }

    #[test]
    fn p2p_frontier_ack_advances_to_accepted_and_never_downgrades(
        item_id in "[a-f0-9]{8,24}",
        peer_id in "[a-z0-9_-]{3,16}",
        seq1 in 1_u64..10_000_u64,
        seq2 in 0_u64..10_000_u64,
        t0 in 1_u64..10_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-p2p", "https://bridge.example");
        // Unknown item fails closed.
        prop_assert!(coord.record_p2p_frontier_ack(&item_id, &peer_id, seq1, t0).is_none());

        let _ = coord.commit_and_queue(item_id.clone(), vec![1, 2, 3], t0);
        let accepted = match coord.record_p2p_frontier_ack(&item_id, peer_id.clone(), seq1, t0 + 1) {
            Some(rec) => rec,
            None => {
                prop_assert!(false, "expected Accepted record");
                unreachable!()
            }
        };
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(accepted.wire_state(), "accepted");
        prop_assert_eq!(accepted.peer_or_host.as_deref(), Some(peer_id.as_str()));

        // Re-queueing or re-acknowledging never downgrades Accepted.
        if let Some(requeued) = coord.queue_for_sync(&item_id, t0 + 2) {
            prop_assert_eq!(requeued.state, CustodyState::Accepted);
        }
        let ack2 = coord.record_p2p_frontier_ack(&item_id, "other-peer", seq2, t0 + 3);
        prop_assert!(ack2.is_some());
        if let Some(rec) = ack2 {
            prop_assert_eq!(rec.state, CustodyState::Accepted);
        }
    }

    #[test]
    fn retention_commitment_requires_accepted_future_expiry_and_non_decreasing_deadline(
        item_id in "[a-f0-9]{8,24}",
        now_ms in 100_u64..100_000_u64,
        delta1 in 1_u64..50_000_u64,
        delta2 in 0_u64..50_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-ret", "https://bridge.example");
        let _ = coord.commit_and_queue(item_id.clone(), vec![9], now_ms);

        // Pending item cannot jump directly to RetainedUntil.
        prop_assert!(
            coord
                .record_retention_commitment(&item_id, "host-a", now_ms + delta1, now_ms)
                .is_none()
        );

        // Advance to Accepted via P2P ack.
        prop_assert!(coord.record_p2p_frontier_ack(&item_id, "peer-a", 1, now_ms).is_some());

        // Non-future expiry (<= now_ms) fails closed.
        prop_assert!(
            coord
                .record_retention_commitment(&item_id, "host-a", now_ms, now_ms)
                .is_none()
        );
        prop_assert!(
            coord
                .record_retention_commitment(&item_id, "host-a", now_ms - 1, now_ms)
                .is_none()
        );

        // Wrong kind fails closed.
        prop_assert!(
            coord
                .record_retention_commitment_for_kind(
                    &item_id,
                    TrackedItemKind::BackupManifest,
                    "host-a",
                    now_ms + delta1,
                    now_ms,
                )
                .is_none()
        );

        // Matching kind + future expiry succeeds.
        let exp1 = now_ms.saturating_add(delta1);
        let retained = match coord.record_retention_commitment_for_kind(
            &item_id,
            TrackedItemKind::GraphEvent,
            "host-a",
            exp1,
            now_ms,
        ) {
            Some(rec) => rec,
            None => {
                prop_assert!(false, "expected RetainedUntil record");
                unreachable!()
            }
        };
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.wire_state(), "retained-until");
        prop_assert_eq!(retained.retained_until_ms, Some(exp1));

        // Attempting to shorten retention expiry fails closed.
        if exp1 > now_ms + 1 {
            prop_assert!(
                coord
                    .record_retention_commitment(&item_id, "host-a", exp1 - 1, now_ms)
                    .is_none()
            );
        }

        // Extending (or keeping equal) retention expiry succeeds.
        let exp2 = exp1.saturating_add(delta2);
        let extended = match coord.record_retention_commitment(&item_id, "host-b", exp2, now_ms) {
            Some(rec) => rec,
            None => {
                prop_assert!(false, "expected extended RetainedUntil record");
                unreachable!()
            }
        };
        prop_assert_eq!(extended.retained_until_ms, Some(exp2));
    }

    #[test]
    fn backup_manifest_lifecycle_and_kind_isolation(
        digest in any::<[u8; 32]>(),
        t0 in 10_u64..10_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-bkp", "https://bridge.example");
        let pending = coord.enqueue_backup_manifest(digest, t0);
        prop_assert_eq!(pending.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(pending.state, CustodyState::Pending);
        prop_assert_eq!(pending.wire_state(), "pending");

        // GraphEvent-only operations fail closed on BackupManifest items.
        prop_assert!(coord.queue_for_sync(&pending.item_id, t0 + 1).is_none());
        prop_assert!(
            coord
                .record_p2p_frontier_ack(&pending.item_id, "peer", 1, t0 + 1)
                .is_none()
        );

        let accepted = match coord.mark_backup_manifest_accepted(digest, "r2-host", t0 + 2) {
            Some(rec) => rec,
            None => {
                prop_assert!(false, "expected accepted backup manifest");
                unreachable!()
            }
        };
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(accepted.wire_state(), "accepted");

        let exp = (t0 + 2).saturating_add(ttl);
        let retained = match coord.record_retention_commitment_for_kind(
            &pending.item_id,
            TrackedItemKind::BackupManifest,
            "r2-host",
            exp,
            t0 + 2,
        ) {
            Some(rec) => rec,
            None => {
                prop_assert!(false, "expected retained backup manifest");
                unreachable!()
            }
        };
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);

        // Re-marking accepted never downgrades RetainedUntil.
        let after_remark = coord.mark_backup_manifest_accepted(digest, "r2-host", t0 + 3);
        prop_assert!(after_remark.is_some());
        if let Some(rec) = after_remark {
            prop_assert_eq!(rec.state, CustodyState::RetainedUntil);
        }
    }

    #[test]
    fn custody_record_and_coordinator_json_wire_roundtrip(
        item_id in "[a-f0-9]{8,24}",
        t0 in 10_u64..10_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-json", "https://bridge.example");
        let _ = coord.commit_and_queue(item_id.clone(), vec![42], t0);
        let _ = coord.record_p2p_frontier_ack(&item_id, "peer-json", 7, t0 + 1);
        let retained = match coord.record_retention_commitment(
            &item_id,
            "host-json",
            t0 + 1 + ttl,
            t0 + 1,
        ) {
            Some(rec) => rec,
            None => {
                prop_assert!(false, "expected RetainedUntil");
                unreachable!()
            }
        };

        let rec_json = match serde_json::to_string(&retained) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "record serialize failed: {err}");
                unreachable!()
            }
        };
        prop_assert!(rec_json.contains("\"retained-until\""));
        let decoded_rec: CustodyRecord = match serde_json::from_str(&rec_json) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "record deserialize failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(&decoded_rec, &retained);

        let coord_json = match serde_json::to_vec(&coord) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "coordinator serialize failed: {err}");
                unreachable!()
            }
        };
        let decoded_coord: HostedGraphSyncCoordinator = match serde_json::from_slice(&coord_json) {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "coordinator deserialize failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(&decoded_coord, &coord);
    }
}
