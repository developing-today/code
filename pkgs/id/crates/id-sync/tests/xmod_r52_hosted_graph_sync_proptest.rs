//! ABI scope: host-side Rust property test (`hosted_graph_sync`); defines no
//! C/WASM FFI exports or Roc platform shims. Guest-to-host ABI contracts live
//! in `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.
//! Companion Roc platform bindings live in `pkgs/id/examples/roc-world/platform.roc`
//! and `pkgs/id/examples/roc-web-wasm/platform.roc` (Refs #20792, #20785).
//!
//! Run 52 property tests for `hosted_graph_sync` custody & outbox state machine (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{CustodyRecord, HostedGraphSyncCoordinator, TrackedItemKind};
use proptest::prelude::*;

proptest! {
    #[test]
    fn graph_event_custody_monotonicity_and_retention_invariants(
        binding in "[a-z0-9_-]{1,16}",
        item_id in "[a-f0-9]{8,32}",
        peer_id in "[a-z0-9_-]{3,16}",
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        t0 in 1_000u64..100_000u64,
        seq1 in 1u64..1_000u64,
        seq2 in 1u64..1_000u64,
        ret_delta1 in 1u64..10_000u64,
        ret_delta2 in 0u64..20_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new(binding, "https://hosted.example.org");
        let saved = coord.record_local_commit(item_id.clone(), payload.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(saved.kind, TrackedItemKind::GraphEvent);
        prop_assert_eq!(coord.pending_count(), 1);

        // Retention before Accepted must fail closed.
        prop_assert!(coord.record_retention_commitment(&item_id, "host-a", t0 + ret_delta1, t0).is_none());

        // Queue advances Saved -> Pending.
        let pending = coord.queue_for_sync(&item_id, t0 + 1).expect("queued");
        prop_assert_eq!(pending.state, CustodyState::Pending);
        prop_assert_eq!(pending.wire_state(), "pending");

        // Re-recording local commit never downgrades Pending back to Saved.
        let idempotent = coord.record_local_commit(item_id.clone(), payload, t0 + 2);
        prop_assert_eq!(idempotent.state, CustodyState::Pending);

        // P2P frontier ack advances Pending -> Accepted and maintains max frontier per peer.
        let acc1 = coord
            .record_p2p_frontier_ack(&item_id, peer_id.clone(), seq1, t0 + 3)
            .expect("accepted");
        prop_assert_eq!(acc1.state, CustodyState::Accepted);
        prop_assert_eq!(acc1.wire_state(), "accepted");

        let _ = coord.record_p2p_frontier_ack(&item_id, peer_id.clone(), seq2, t0 + 4);
        let expected_frontier = seq1.max(seq2);
        prop_assert_eq!(coord.p2p_peer_frontiers().get(&peer_id).copied(), Some(expected_frontier));

        // Non-future retention fails closed.
        let now_ret = t0 + 10;
        prop_assert!(coord.record_retention_commitment(&item_id, "host-a", now_ret, now_ret).is_none());

        // Future retention succeeds and clears outbox.
        let exp1 = now_ret + ret_delta1;
        let ret1 = coord
            .record_retention_commitment(&item_id, "host-a", exp1, now_ret)
            .expect("retention recorded");
        prop_assert_eq!(ret1.state, CustodyState::RetainedUntil);
        prop_assert_eq!(ret1.wire_state(), "retained-until");
        prop_assert_eq!(ret1.retained_until_ms, Some(exp1));
        prop_assert_eq!(coord.pending_count(), 0);

        // Downgrading retention expiry fails closed; extending succeeds.
        let exp2 = now_ret + 1 + ret_delta2;
        let res2 = coord.record_retention_commitment(&item_id, "host-b", exp2, now_ret + 1);
        if exp2 < exp1 || exp2 <= now_ret + 1 {
            prop_assert!(res2.is_none());
            prop_assert_eq!(
                coord.custody_of(&item_id).and_then(|r| r.retained_until_ms),
                Some(exp1)
            );
        } else {
            let r2 = res2.expect("retention extended");
            prop_assert_eq!(r2.retained_until_ms, Some(exp2));
        }

        // JSON serde roundtrip preserves CustodyRecord verbatim.
        let cur = coord.custody_of(&item_id).expect("tracked").clone();
        let json = serde_json::to_string(&cur).expect("serialize CustodyRecord");
        let parsed: CustodyRecord = serde_json::from_str(&json).expect("deserialize CustodyRecord");
        prop_assert_eq!(parsed, cur);
    }

    #[test]
    fn backup_manifest_lifecycle_and_kind_isolation(
        digest in any::<[u8; 32]>(),
        t0 in 1_000u64..100_000u64,
        delta in 1u64..50_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("b-1", "https://hosted.example.org");
        let rec = coord.enqueue_backup_manifest(digest, t0);
        prop_assert_eq!(rec.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(rec.state, CustodyState::Pending);
        prop_assert_eq!(coord.pending_count(), 1);

        // GraphEvent-only operations fail closed on BackupManifest items.
        prop_assert!(coord.queue_for_sync(&rec.item_id, t0 + 1).is_none());
        prop_assert!(coord.record_p2p_frontier_ack(&rec.item_id, "peer-1", 10, t0 + 1).is_none());

        // Accepting manifest transitions Pending -> Accepted and drains outbox.
        let acc = coord
            .mark_backup_manifest_accepted(digest, "vault-host", t0 + 2)
            .expect("manifest accepted");
        prop_assert_eq!(acc.state, CustodyState::Accepted);
        prop_assert_eq!(coord.pending_count(), 0);

        // Kind-checked retention rejects mismatched kind and accepts BackupManifest.
        prop_assert!(
            coord
                .record_retention_commitment_for_kind(
                    &rec.item_id,
                    TrackedItemKind::GraphEvent,
                    "vault-host",
                    t0 + 2 + delta,
                    t0 + 2,
                )
                .is_none()
        );
        let ret = coord
            .record_retention_commitment_for_kind(
                &rec.item_id,
                TrackedItemKind::BackupManifest,
                "vault-host",
                t0 + 2 + delta,
                t0 + 2,
            )
            .expect("backup manifest retained");
        prop_assert_eq!(ret.state, CustodyState::RetainedUntil);

        // Re-accepting never downgrades RetainedUntil.
        let still_ret = coord
            .mark_backup_manifest_accepted(digest, "vault-host-2", t0 + 3)
            .expect("idempotent accept");
        prop_assert_eq!(still_ret.state, CustodyState::RetainedUntil);
        prop_assert_eq!(coord.custody_of_manifest(&digest), Some(&still_ret));
    }

    #[test]
    fn summary_counts_always_partition_all_tracked_records(
        events in prop::collection::btree_set("[a-f0-9]{8,16}", 0..=8),
        manifests in prop::collection::btree_set(any::<[u8; 32]>(), 0..=6),
        queue_mask in any::<u8>(),
        ack_mask in any::<u8>(),
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("sum-1", "https://hosted.example.org");
        for (idx, eid) in events.iter().enumerate() {
            coord.record_local_commit(eid.clone(), vec![1, 2, 3], 100);
            if (queue_mask & (1u8 << (idx % 8))) != 0 {
                let _ = coord.queue_for_sync(eid, 101);
            }
            if (ack_mask & (1u8 << (idx % 8))) != 0 {
                let _ = coord.record_p2p_frontier_ack(eid, "p1", 1, 102);
            }
        }
        for (idx, digest) in manifests.iter().enumerate() {
            coord.enqueue_backup_manifest(*digest, 200);
            if (ack_mask & (1u8 << (idx % 8))) != 0 {
                let _ = coord.mark_backup_manifest_accepted(*digest, "h1", 201);
            }
        }

        let summary = coord.summary();
        let total = summary.saved + summary.pending + summary.accepted + summary.retained_until;
        prop_assert_eq!(total, coord.all_custody().len());
        prop_assert_eq!(summary.outbox_len, coord.pending_count());
    }
}
