//! Property-based tests for `hosted_graph_sync` and `protocol::ranked`
//! (`id-sync` crate audit, Refs #4406, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{
    CustodyRecord, CustodySummary, HostedGraphSyncCoordinator, SyncDirection, TrackedItemKind,
};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use proptest::prelude::*;

fn arb_find_window() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        (0u32..=MAX_FIND_ROWS).prop_map(FindWindow::First),
        (0u32..=MAX_FIND_ROWS).prop_map(FindWindow::Last),
    ]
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

#[test]
fn ranked_find_window_bounds_and_sync_direction_serde() {
    assert_eq!(MAX_FIND_ROWS, 4096);
    assert_eq!(FindWindow::Count.rows(), 0);
    assert!(RankedFind::new("abc", true, Some(FindWindow::Count), &[]).is_ok());
    assert!(RankedFind::new("abc", true, Some(FindWindow::First(MAX_FIND_ROWS)), &[]).is_ok());
    assert!(RankedFind::new("abc", false, Some(FindWindow::Last(MAX_FIND_ROWS)), &[]).is_ok());
    assert!(RankedFind::new("abc", true, Some(FindWindow::First(MAX_FIND_ROWS + 1)), &[]).is_err());
    assert!(RankedFind::new("abc", false, Some(FindWindow::Last(MAX_FIND_ROWS + 1)), &[]).is_err());

    let empty = RankedFind::new("abc", true, None, &[]).expect("unbounded RankedFind");
    {
        let (total, matches) = empty.finish();
        assert_eq!(total, 0);
        assert!(matches.is_empty());
    }

    for dir in [
        SyncDirection::Push,
        SyncDirection::Pull,
        SyncDirection::Both,
    ] {
        let encoded = serde_json::to_string(&dir).expect("serialize SyncDirection");
        let decoded: SyncDirection =
            serde_json::from_str(&encoded).expect("deserialize SyncDirection");
        assert_eq!(decoded, dir);
    }
}

proptest! {
    #[test]
    fn ranked_find_window_rows_and_serde_roundtrip(
        window in arb_find_window(),
        extra in 1u32..10_000u32,
        prefer_name in any::<bool>(),
        query in "[a-zA-Z0-9._-]{0,16}",
    ) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let json = serde_json::to_string(&window).expect("serialize FindWindow");
        let back: FindWindow = serde_json::from_str(&json).expect("deserialize FindWindow");
        prop_assert_eq!(back, window);

        let finder = RankedFind::new(&query, prefer_name, Some(window), &[])
            .expect("window within MAX_FIND_ROWS must succeed");
        {
            let (total, matches) = finder.finish();
            prop_assert_eq!(total, 0);
            prop_assert!(matches.is_empty());
        }

        let over = MAX_FIND_ROWS.saturating_add(extra);
        prop_assert!(RankedFind::new(&query, prefer_name, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new(&query, prefer_name, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn hosted_graph_sync_custody_record_and_summary_serde_roundtrip(
        item_id in "[0-9a-f]{16,64}",
        kind in arb_tracked_kind(),
        state in arb_custody_state(),
        retained_until_ms in prop::option::of(any::<u64>()),
        peer_or_host in prop::option::of("[a-z0-9._-]{1,20}"),
        updated_at_ms in any::<u64>(),
        last_refusal in prop::option::of("[a-z0-9: _-]{1,24}"),
        saved in 0usize..100,
        pending in 0usize..100,
        accepted in 0usize..100,
        retained_until in 0usize..100,
        refused in 0usize..100,
        outbox_len in 0usize..100,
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
        prop_assert_eq!(record.wire_state(), state.as_wire());

        let json = serde_json::to_string(&record).expect("serialize CustodyRecord");
        prop_assert!(json.contains(state.as_wire()));
        let back: CustodyRecord = serde_json::from_str(&json).expect("deserialize CustodyRecord");
        prop_assert_eq!(back, record);

        let summary = CustodySummary {
            saved,
            pending,
            accepted,
            retained_until,
            refused,
            outbox_len,
        };
        let sum_json = serde_json::to_string(&summary).expect("serialize CustodySummary");
        let sum_back: CustodySummary =
            serde_json::from_str(&sum_json).expect("deserialize CustodySummary");
        prop_assert_eq!(sum_back, summary);
    }

    #[test]
    fn hosted_graph_sync_monotonic_custody_and_retention_invariants(
        item_id in "[0-9a-f]{16,32}",
        event_bytes in prop::collection::vec(any::<u8>(), 1..32),
        manifest_digest in any::<[u8; 32]>(),
        t0 in 1_000u64..1_000_000u64,
        seq in 1u64..10_000u64,
        delta1 in 1u64..50_000u64,
        delta2 in 1u64..50_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("binding-1", "https://hosted.example");
        prop_assert_eq!(coord.binding_id(), "binding-1");
        prop_assert_eq!(coord.hosted_url(), "https://hosted.example");
        prop_assert_eq!(coord.last_sync_at_ms(), None);
        prop_assert!(coord.hosted_heads().is_empty());

        // Local commit -> Saved.
        let saved = coord.record_local_commit(item_id.clone(), event_bytes.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");

        // Retention commitment fails closed before Accepted.
        prop_assert!(
            coord
                .record_retention_commitment(&item_id, "host-a", t0.saturating_add(delta1), t0)
                .is_none()
        );

        // Queue -> Pending; repeat local commit never downgrades.
        let pending = coord
            .queue_for_sync(&item_id, t0.saturating_add(1))
            .expect("queued graph event must advance to Pending");
        prop_assert_eq!(pending.state, CustodyState::Pending);
        let repeat = coord.record_local_commit(item_id.clone(), event_bytes, t0.saturating_add(2));
        prop_assert_eq!(repeat.state, CustodyState::Pending);

        // P2P frontier ack -> Accepted.
        let accepted = coord
            .record_p2p_frontier_ack(&item_id, "peer-1", seq, t0.saturating_add(3))
            .expect("p2p ack must advance to Accepted");
        prop_assert_eq!(accepted.state, CustodyState::Accepted);

        // Non-future retention fails closed; wrong kind fails closed.
        let t_now = t0.saturating_add(4);
        prop_assert!(coord.record_retention_commitment(&item_id, "host-a", t_now, t_now).is_none());
        prop_assert!(
            coord
                .record_retention_commitment_for_kind(
                    &item_id,
                    TrackedItemKind::BackupManifest,
                    "host-a",
                    t_now.saturating_add(delta1),
                    t_now,
                )
                .is_none()
        );

        // Valid future retention -> RetainedUntil; downgrade fails closed; extension succeeds.
        let expiry1 = t_now.saturating_add(delta1);
        let retained = coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::GraphEvent,
                "host-a",
                expiry1,
                t_now,
            )
            .expect("valid retention must succeed");
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.wire_state(), "retained-until");
        prop_assert_eq!(retained.retained_until_ms, Some(expiry1));

        if expiry1 > t_now + 1 {
            prop_assert!(
                coord
                    .record_retention_commitment(&item_id, "host-a", expiry1 - 1, t_now)
                    .is_none()
            );
        }
        let expiry2 = expiry1.saturating_add(delta2);
        let extended = coord
            .record_retention_commitment(&item_id, "host-b", expiry2, t_now)
            .expect("extending retention expiry must succeed");
        prop_assert_eq!(extended.retained_until_ms, Some(expiry2));

        // BackupManifest hook: Pending -> Accepted via mark_backup_manifest_accepted.
        let manifest_rec = coord.enqueue_backup_manifest(manifest_digest, t_now);
        prop_assert_eq!(manifest_rec.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(manifest_rec.state, CustodyState::Pending);
        let manifest_acc = coord
            .mark_backup_manifest_accepted(manifest_digest, "host-b", t_now.saturating_add(1))
            .expect("manifest acceptance must succeed");
        prop_assert_eq!(manifest_acc.state, CustodyState::Accepted);

        // Coordinator JSON round-trip preserves all tracked records.
        let coord_json = serde_json::to_string(&coord).expect("serialize coordinator");
        let coord_back: HostedGraphSyncCoordinator =
            serde_json::from_str(&coord_json).expect("deserialize coordinator");
        prop_assert_eq!(coord_back, coord);
    }
}
