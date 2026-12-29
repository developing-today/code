//! Property-based audit suite for `id_sync::hosted_graph_sync` (Refs #4406, #25105).
//!
//! Covers multi-item custody state-machine monotonicity (`Saved -> Pending ->
//! Accepted -> RetainedUntil`), P2P peer frontier maximum tracking across
//! out-of-order sequences, fail-closed retention-commitment boundary guards,
//! `CustodySummary` conservation laws, and `CustodyRecord` JSON wire round-trips.

use std::collections::BTreeMap;

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{
    CustodyRecord, CustodySummary, HostedGraphSyncCoordinator, TrackedItemKind,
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
    fn multi_item_custody_transitions_preserve_summary_and_outbox_invariants(
        n_saved in 0_usize..=4_usize,
        n_pending in 0_usize..=4_usize,
        n_accepted in 0_usize..=4_usize,
        n_retained in 0_usize..=4_usize,
        manifest_digests in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        base_ts in 1_u64..=10_000_u64,
        ret_span in 10_u64..=50_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("tenant-audit", "https://hosted.example");
        prop_assert_eq!(coord.binding_id(), "tenant-audit");
        prop_assert_eq!(coord.hosted_url(), "https://hosted.example");
        prop_assert_eq!(coord.last_sync_at_ms(), None);

        for idx in 0..n_saved {
            let id = format!("ev-saved-{idx}");
            let rec = coord.record_local_commit(id, vec![1, 2], base_ts);
            prop_assert_eq!(rec.state, CustodyState::Saved);
            prop_assert_eq!(rec.kind, TrackedItemKind::GraphEvent);
        }

        for idx in 0..n_pending {
            let id = format!("ev-pending-{idx}");
            let rec = coord.commit_and_queue(id.clone(), vec![3, 4], base_ts);
            prop_assert_eq!(rec.state, CustodyState::Pending);
            // Re-committing an already Pending item must never downgrade it.
            let again = coord.record_local_commit(id, vec![3, 4], base_ts.saturating_add(1));
            prop_assert_eq!(again.state, CustodyState::Pending);
        }

        for idx in 0..n_accepted {
            let id = format!("ev-accepted-{idx}");
            coord.commit_and_queue(id.clone(), vec![5, 6], base_ts);
            let seq = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            let ack = coord.record_p2p_frontier_ack(&id, "peer-main", seq, base_ts.saturating_add(2));
            prop_assert!(ack.is_some());
            if let Some(rec) = ack {
                prop_assert_eq!(rec.state, CustodyState::Accepted);
                prop_assert_eq!(rec.wire_state(), "accepted");
            }
        }

        for idx in 0..n_retained {
            let id = format!("ev-retained-{idx}");
            coord.commit_and_queue(id.clone(), vec![7, 8], base_ts);
            let ack = coord.record_p2p_frontier_ack(&id, "peer-main", 100, base_ts.saturating_add(2));
            prop_assert!(ack.is_some());
            let until = base_ts.saturating_add(3).saturating_add(ret_span);
            let ret = coord.record_retention_commitment_for_kind(
                &id,
                TrackedItemKind::GraphEvent,
                "host-a",
                until,
                base_ts.saturating_add(3),
            );
            prop_assert!(ret.is_some());
            if let Some(rec) = ret {
                prop_assert_eq!(rec.state, CustodyState::RetainedUntil);
                prop_assert_eq!(rec.retained_until_ms, Some(until));
            }
        }

        let mut unique_manifests = 0_usize;
        let mut seen_digests = std::collections::BTreeSet::new();
        for digest in manifest_digests {
            let is_new = seen_digests.insert(digest);
            let rec = coord.enqueue_backup_manifest(digest, base_ts);
            prop_assert_eq!(rec.kind, TrackedItemKind::BackupManifest);
            prop_assert_eq!(rec.state, CustodyState::Pending);
            prop_assert_eq!(coord.custody_of_manifest(&digest), Some(&rec));
            if is_new {
                unique_manifests = unique_manifests.saturating_add(1);
            }
        }

        let summary: CustodySummary = coord.summary();
        let sum_states = summary
            .saved
            .saturating_add(summary.pending)
            .saturating_add(summary.accepted)
            .saturating_add(summary.retained_until);
        prop_assert_eq!(summary.saved, n_saved);
        prop_assert_eq!(summary.pending, n_pending.saturating_add(unique_manifests));
        prop_assert_eq!(summary.accepted, n_accepted);
        prop_assert_eq!(summary.retained_until, n_retained);
        prop_assert_eq!(sum_states, coord.all_custody().len());
        prop_assert_eq!(summary.outbox_len, coord.pending_count());
    }

    #[test]
    fn p2p_peer_frontiers_are_monotonically_non_decreasing_across_peers(
        acks in prop::collection::vec(
            (prop_oneof![Just("peer-a"), Just("peer-b"), Just("peer-c")], any::<u64>()),
            1..=16,
        ),
        base_ts in 1_u64..=10_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("tenant-frontiers", "https://hosted.example");
        coord.commit_and_queue("ev-shared", vec![42], base_ts);

        let mut expected_max: BTreeMap<&str, u64> = BTreeMap::new();
        for (step, (peer, seq)) in acks.into_iter().enumerate() {
            let ts = base_ts.saturating_add(u64::try_from(step).unwrap_or(0)).saturating_add(1);
            let res = coord.record_p2p_frontier_ack("ev-shared", peer, seq, ts);
            prop_assert!(res.is_some());
            expected_max
                .entry(peer)
                .and_modify(|cur| {
                    if seq > *cur {
                        *cur = seq;
                    }
                })
                .or_insert(seq);
        }

        for (peer, max_seq) in expected_max {
            prop_assert_eq!(coord.p2p_peer_frontiers().get(peer).copied(), Some(max_seq));
        }
    }

    #[test]
    fn retention_boundary_guards_and_kind_isolation_fail_closed(
        digest in any::<[u8; 32]>(),
        host in "[a-z0-9.-]{1,20}",
        t0 in 10_u64..=50_000_u64,
        span in 5_u64..=50_000_u64,
        ext in 1_u64..=50_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("tenant-guards", "https://hosted.example");

        // Unknown item fails closed.
        prop_assert!(coord.queue_for_sync("missing-id", t0).is_none());
        prop_assert!(coord.record_p2p_frontier_ack("missing-id", "peer-x", 1, t0).is_none());
        prop_assert!(coord.record_retention_commitment("missing-id", host.clone(), t0.saturating_add(10), t0).is_none());

        // Enqueue manifest and verify GraphEvent-only operations fail closed.
        let mrec = coord.enqueue_backup_manifest(digest, t0);
        prop_assert!(coord.queue_for_sync(&mrec.item_id, t0.saturating_add(1)).is_none());
        prop_assert!(coord.record_p2p_frontier_ack(&mrec.item_id, "peer-x", 1, t0.saturating_add(1)).is_none());
        // Retention before Accepted fails closed.
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &mrec.item_id,
                TrackedItemKind::BackupManifest,
                host.clone(),
                t0.saturating_add(span),
                t0.saturating_add(1),
            )
            .is_none());

        // Accept manifest, then test boundary retention rejections.
        let accepted = coord.mark_backup_manifest_accepted(digest, host.clone(), t0.saturating_add(2));
        prop_assert!(accepted.is_some());

        let now = t0.saturating_add(3);
        // Non-future expiry (equal or past) must fail closed.
        prop_assert!(coord.record_retention_commitment(&mrec.item_id, host.clone(), now, now).is_none());
        prop_assert!(coord.record_retention_commitment(&mrec.item_id, host.clone(), now.saturating_sub(1), now).is_none());

        // Wrong TrackedItemKind must fail closed without mutating state.
        let first_until = now.saturating_add(span);
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &mrec.item_id,
                TrackedItemKind::GraphEvent,
                host.clone(),
                first_until,
                now,
            )
            .is_none());
        if let Some(cur) = coord.custody_of(&mrec.item_id) {
            prop_assert_eq!(cur.state, CustodyState::Accepted);
        } else {
            prop_assert!(false, "manifest record should still exist");
        }

        // Valid retention succeeds.
        let retained = coord.record_retention_commitment_for_kind(
            &mrec.item_id,
            TrackedItemKind::BackupManifest,
            host.clone(),
            first_until,
            now,
        );
        prop_assert!(retained.is_some());

        // Shorter retention expiry fails closed.
        prop_assert!(coord
            .record_retention_commitment(&mrec.item_id, host.clone(), first_until.saturating_sub(1), now)
            .is_none());

        // Strictly longer retention expiry succeeds.
        let extended_until = first_until.saturating_add(ext);
        let extended = coord.record_retention_commitment(&mrec.item_id, host.clone(), extended_until, now.saturating_add(1));
        prop_assert!(extended.is_some());
        if let Some(rec) = extended {
            prop_assert_eq!(rec.retained_until_ms, Some(extended_until));
            prop_assert_eq!(rec.state, CustodyState::RetainedUntil);
        }

        // Re-accepting a RetainedUntil manifest never downgrades it.
        let reaccepted = coord.mark_backup_manifest_accepted(digest, host, now.saturating_add(2));
        prop_assert!(reaccepted.is_some());
        if let Some(rec) = reaccepted {
            prop_assert_eq!(rec.state, CustodyState::RetainedUntil);
            prop_assert_eq!(rec.retained_until_ms, Some(extended_until));
        }
    }

    #[test]
    fn custody_record_json_roundtrip_and_invalid_wire_state_rejected(
        item_id in "[0-9a-f]{1,32}",
        kind in arb_kind(),
        state in arb_custody_state(),
        retained_until_ms in prop::option::of(any::<u64>()),
        peer_or_host in prop::option::of("[a-z0-9.-]{1,20}"),
        updated_at_ms in any::<u64>(),
        last_refusal in prop::option::of("[a-z0-9_: -]{1,24}"),
        bad_wire in "[a-z-]{1,16}".prop_filter(
            "must not be valid wire state",
            |s| !matches!(s.as_str(), "saved" | "pending" | "accepted" | "retained-until"),
        ),
    ) {
        let record = CustodyRecord {
            item_id: item_id.clone(),
            kind,
            state,
            retained_until_ms,
            peer_or_host,
            updated_at_ms,
            last_refusal,
        };
        let encoded = serde_json::to_vec(&record);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<CustodyRecord, _> = serde_json::from_slice(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(&back, &record);
                prop_assert_eq!(back.wire_state(), state.as_wire());
            }
        }

        let bad_json = serde_json::json!({
            "item_id": item_id,
            "kind": "graph_event",
            "state": bad_wire,
            "retained_until_ms": null,
            "peer_or_host": null,
            "updated_at_ms": 0,
            "last_refusal": null
        });
        prop_assert!(serde_json::from_value::<CustodyRecord>(bad_json).is_err());
    }
}
