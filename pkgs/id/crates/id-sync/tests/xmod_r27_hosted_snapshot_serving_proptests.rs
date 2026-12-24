#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `hosted_graph_sync` and `snapshot_serving`.
//!
//! Covers:
//! - `CustodyRecord` JSON wire round-trip and invalid wire-state rejection.
//! - Monotonic custody progression (`saved` -> `pending` -> `accepted` -> `retained-until`),
//!   fail-closed retention checks, kind enforcement, and outbox/summary invariants.
//! - Monotonic `p2p_peer_frontiers` tracking under out-of-order acknowledgements.
//! - `SnapshotServing::serve_page` exact partition, resume invariants, out-of-range
//!   `from` handling, owner concurrency ceilings, and platform limit clamping.

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{CustodyRecord, HostedGraphSyncCoordinator, TrackedItemKind};
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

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
    fn custody_record_json_round_trip_preserves_verbatim_wire_state(
        item_id in "[a-f0-9]{8,32}",
        kind in arb_tracked_kind(),
        state in arb_custody_state(),
        retained_until_ms in proptest::option::of(1u64..10_000_000u64),
        peer_or_host in proptest::option::of("[a-z0-9-]{3,16}"),
        updated_at_ms in 0u64..10_000_000u64,
        last_refusal in proptest::option::of("[a-z0-9: _-]{3,32}"),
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
        let encoded = serde_json::to_string(&record).expect("serialize CustodyRecord");
        prop_assert!(encoded.contains(record.wire_state()));
        let decoded: CustodyRecord =
            serde_json::from_str(&encoded).expect("deserialize CustodyRecord");
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn custody_record_rejects_unknown_wire_state(
        bad_state in "[a-z_-]{1,20}".prop_filter(
            "must not be a valid custody wire state",
            |s| !matches!(s.as_str(), "saved" | "pending" | "accepted" | "retained-until"),
        ),
    ) {
        let raw = serde_json::json!({
            "item_id": "deadbeef",
            "kind": "graph_event",
            "state": bad_state,
            "retained_until_ms": null,
            "peer_or_host": null,
            "updated_at_ms": 1,
            "last_refusal": null,
        });
        let parsed: Result<CustodyRecord, _> = serde_json::from_value(raw);
        prop_assert!(parsed.is_err());
    }

    #[test]
    fn hosted_graph_sync_monotonic_custody_and_fail_closed_retention(
        item_id in "[a-f0-9]{16}",
        payload in proptest::collection::vec(any::<u8>(), 1..64),
        t0 in 1_000u64..100_000u64,
        delta1 in 1u64..10_000u64,
        delta2 in 1u64..10_000u64,
        seq_a in 1u64..10_000u64,
        seq_b in 1u64..10_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://hosted.example");
        let saved = coord.record_local_commit(item_id.clone(), payload.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(coord.pending_count(), 1);

        // Retention before Accepted must fail closed.
        let t1 = t0.saturating_add(delta1);
        prop_assert!(coord
            .record_retention_commitment(&item_id, "host-a", t1.saturating_add(500), t1)
            .is_none());

        // Queueing advances Saved -> Pending.
        let pending = coord.queue_for_sync(&item_id, t1).expect("queue_for_sync");
        prop_assert_eq!(pending.state, CustodyState::Pending);
        prop_assert_eq!(pending.wire_state(), "pending");

        // Re-committing is idempotent and never downgrades Pending -> Saved.
        let replay = coord.record_local_commit(item_id.clone(), payload, t1.saturating_add(1));
        prop_assert_eq!(replay.state, CustodyState::Pending);

        // P2P frontier ack advances Pending -> Accepted and tracks monotonic peer frontier.
        let ack1 = coord
            .record_p2p_frontier_ack(&item_id, "peer-1", seq_a, t1.saturating_add(2))
            .expect("first p2p ack");
        prop_assert_eq!(ack1.state, CustodyState::Accepted);
        let ack2 = coord
            .record_p2p_frontier_ack(&item_id, "peer-1", seq_b, t1.saturating_add(3))
            .expect("second p2p ack");
        prop_assert_eq!(ack2.state, CustodyState::Accepted);
        prop_assert_eq!(
            coord.p2p_peer_frontiers().get("peer-1").copied(),
            Some(seq_a.max(seq_b))
        );

        // Non-future retention expiry must fail closed.
        let t2 = t1.saturating_add(delta2);
        prop_assert!(coord
            .record_retention_commitment(&item_id, "host-a", t2, t2)
            .is_none());

        // Wrong kind must fail closed with zero state mutation.
        let expiry_hi = t2.saturating_add(5_000);
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::BackupManifest,
                "host-a",
                expiry_hi,
                t2,
            )
            .is_none());
        prop_assert_eq!(
            coord.custody_of(&item_id).map(|r| r.state),
            Some(CustodyState::Accepted)
        );

        // Valid retention advances to RetainedUntil and clears outbox.
        let retained = coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::GraphEvent,
                "host-a",
                expiry_hi,
                t2,
            )
            .expect("valid retention");
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.wire_state(), "retained-until");
        prop_assert_eq!(coord.pending_count(), 0);

        // Expiry downgrade must fail closed.
        prop_assert!(coord
            .record_retention_commitment(&item_id, "host-a", expiry_hi.saturating_sub(1), t2)
            .is_none());

        // Summary counts match total tracked records.
        let summary = coord.summary();
        let total = summary.saved + summary.pending + summary.accepted + summary.retained_until;
        prop_assert_eq!(total, coord.all_custody().len());
        prop_assert_eq!(summary.retained_until, 1);
        prop_assert_eq!(summary.outbox_len, 0);
    }

    #[test]
    fn hosted_graph_sync_backup_manifest_lifecycle(
        digest in any::<[u8; 32]>(),
        t0 in 1_000u64..100_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-m2", "https://hosted.example");
        let queued = coord.enqueue_backup_manifest(digest, t0);
        prop_assert_eq!(queued.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(queued.state, CustodyState::Pending);
        prop_assert_eq!(coord.pending_count(), 1);
        prop_assert!(coord.custody_of_manifest(&digest).is_some());

        // GraphEvent-only operations fail closed on BackupManifest items.
        prop_assert!(coord.queue_for_sync(&queued.item_id, t0.saturating_add(1)).is_none());
        prop_assert!(coord
            .record_p2p_frontier_ack(&queued.item_id, "peer-x", 1, t0.saturating_add(1))
            .is_none());

        let accepted = coord
            .mark_backup_manifest_accepted(digest, "backup-host", t0.saturating_add(10))
            .expect("accept backup manifest");
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(coord.pending_count(), 0);

        let retained = coord
            .record_retention_commitment_for_kind(
                &accepted.item_id,
                TrackedItemKind::BackupManifest,
                "backup-host",
                t0.saturating_add(10_000),
                t0.saturating_add(20),
            )
            .expect("retain backup manifest");
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(coord.summary().retained_until, 1);
    }

    #[test]
    fn snapshot_serving_pages_partition_cut_without_loss_or_duplication(
        obj_lens in proptest::collection::vec(1usize..64usize, 0..24),
        max_objects in 1u64..8u64,
        max_bytes in 16u64..256u64,
    ) {
        let snapshot: Vec<Vec<u8>> = obj_lens
            .iter()
            .enumerate()
            .map(|(idx, &len)| vec![(idx & 0xff) as u8; len])
            .collect();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 100,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0u64;
        let mut steps = 0usize;
        loop {
            steps += 1;
            prop_assert!(steps <= snapshot.len() + 2, "paging must terminate");
            let ctx = SnapshotReadContext {
                owner: "owner-1",
                share: "share-1",
                reader: "reader-1",
                owner_tuned_limits: None,
                now_ms: 1_000,
            };
            let page = serving
                .serve_page(&ctx, &snapshot, cursor)
                .expect("serve_page within generous limits");
            prop_assert_eq!(page.fetch.capped_by.is_some(), page.fetch.resume_from.is_some());
            prop_assert_eq!(page.objects.len() as u64, page.fetch.objects);
            for item in page.objects {
                collected.push(item.clone());
            }
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor, "resume_from must strictly advance");
                    cursor = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(collected, snapshot);
    }

    #[test]
    fn snapshot_serving_out_of_range_and_concurrency_and_clamping(
        obj_count in 1usize..12usize,
        overshoot in 0u64..100u64,
        platform_cap in 1u64..4u64,
        owner_requested in 1u64..16u64,
        max_conc in 1u32..4u32,
    ) {
        let snapshot: Vec<Vec<u8>> = (0..obj_count).map(|i| vec![i as u8; 8]).collect();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let platform_ceilings = ShareServingLimits {
            max_objects_per_fetch: platform_cap,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: 100,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: owner_requested,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: 100,
        };
        let mut serving = SnapshotServing::new(owner_limits, platform_ceilings);

        // Out-of-range `from` returns an empty complete page without panicking.
        let ctx_oob = SnapshotReadContext {
            owner: "owner-a",
            share: "share-a",
            reader: "reader-a",
            owner_tuned_limits: Some(&tuned),
            now_ms: 10_000,
        };
        let oob = serving
            .serve_page(&ctx_oob, &snapshot, (obj_count as u64).saturating_add(overshoot))
            .expect("out-of-range fetch returns empty complete page");
        prop_assert!(oob.objects.is_empty());
        prop_assert_eq!(oob.fetch.capped_by, None);
        prop_assert_eq!(oob.fetch.resume_from, None);

        // Effective object cap never exceeds platform_cap even if owner_requested > platform_cap.
        let first = serving
            .serve_page(&ctx_oob, &snapshot, 0)
            .expect("first clamped page");
        let expected_cap = platform_cap.min(owner_requested);
        prop_assert!(first.objects.len() as u64 <= expected_cap);

        // Saturating owner concurrency causes OwnerConcurrencyExceeded.
        for _ in 0..max_conc {
            serving.begin_owner_fetch("owner-a").expect("acquire slot");
        }
        let refused = serving.serve_page(&ctx_oob, &snapshot, 0);
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerConcurrencyExceeded));

        // Releasing slots (plus extra no-op releases) restores serving.
        for _ in 0..=max_conc {
            serving.end_owner_fetch("owner-a");
        }
        serving.prune(100_000);
        prop_assert!(serving.serve_page(&ctx_oob, &snapshot, 0).is_ok());
    }
}
