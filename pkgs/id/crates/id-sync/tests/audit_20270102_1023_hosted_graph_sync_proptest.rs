//! Property-based tests for `id_sync::hosted_graph_sync`.
//!
//! Covers `HostedGraphSyncCoordinator` local-commit/queue monotonicity,
//! idempotent replays never downgrading custody evidence, fail-closed
//! `queue_for_sync`, and verbatim `CustodyState` JSON wire-state round-trips.

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{
    CustodyRecord, HostedGraphSyncCoordinator, SyncDirection, TrackedItemKind,
};
use proptest::prelude::*;

#[test]
fn sync_direction_and_custody_wire_states_round_trip() {
    for dir in [
        SyncDirection::Push,
        SyncDirection::Pull,
        SyncDirection::Both,
    ] {
        let encoded = serde_json::to_vec(&dir);
        assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<SyncDirection, _> = serde_json::from_slice(&bytes);
            assert_eq!(decoded.ok(), Some(dir));
        }
    }

    for state in [
        CustodyState::Saved,
        CustodyState::Pending,
        CustodyState::Accepted,
        CustodyState::RetainedUntil,
    ] {
        let rec = CustodyRecord {
            item_id: "ev-wire".to_owned(),
            kind: TrackedItemKind::GraphEvent,
            state,
            retained_until_ms: (state == CustodyState::RetainedUntil).then_some(99_000),
            peer_or_host: Some("host-1".to_owned()),
            updated_at_ms: 1_000,
            last_refusal: None,
        };
        assert_eq!(rec.wire_state(), state.as_wire());
        let json_val = serde_json::to_value(&rec);
        assert!(json_val.is_ok());
        if let Ok(val) = json_val {
            assert_eq!(val["state"], serde_json::json!(state.as_wire()));
            let back: Result<CustodyRecord, _> = serde_json::from_value(val);
            assert_eq!(back.ok(), Some(rec));
        }
    }
}

proptest! {
    #[test]
    fn coordinator_local_commit_and_queue_are_monotonic_and_idempotent(
        binding_id in "[a-z0-9-]{1,16}",
        item_a in "[a-z0-9-]{1,16}",
        item_b in "[a-z0-9-]{1,16}",
        missing in "[a-z0-9-]{1,16}",
        bytes_a in prop::collection::vec(any::<u8>(), 1..32),
        bytes_b in prop::collection::vec(any::<u8>(), 1..32),
        t1 in 1u64..10_000,
        dt in 1u64..10_000,
    ) {
        prop_assume!(item_a != item_b && missing != item_a && missing != item_b);
        let t2 = t1.saturating_add(dt);

        let mut coord = HostedGraphSyncCoordinator::new(
            binding_id.clone(),
            "https://hosted.example.org",
        );
        prop_assert_eq!(coord.binding_id(), binding_id.as_str());
        prop_assert_eq!(coord.hosted_url(), "https://hosted.example.org");
        prop_assert_eq!(coord.last_sync_at_ms(), None);
        prop_assert!(coord.hosted_heads().is_empty());
        prop_assert!(coord.p2p_peer_frontiers().is_empty());

        // Unknown item fails closed on queue_for_sync.
        prop_assert_eq!(coord.queue_for_sync(&missing, t1), None);

        // Local commit starts at Saved.
        let saved = coord.record_local_commit(item_a.clone(), bytes_a.clone(), t1);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(coord.pending_count(), 1);
        let s1 = coord.summary();
        prop_assert_eq!(s1.saved, 1);
        prop_assert_eq!(s1.pending, 0);
        prop_assert_eq!(s1.outbox_len, 1);

        // Queuing advances Saved -> Pending.
        let queued = coord
            .queue_for_sync(&item_a, t2)
            .ok_or_else(|| TestCaseError::fail("expected queue_for_sync to succeed"))?;
        prop_assert_eq!(queued.state, CustodyState::Pending);
        prop_assert_eq!(queued.wire_state(), "pending");

        // Replaying record_local_commit must never downgrade Pending -> Saved.
        let replayed = coord.record_local_commit(item_a.clone(), bytes_a, t2);
        prop_assert_eq!(replayed.state, CustodyState::Pending);

        // commit_and_queue lands directly in Pending.
        let b_rec = coord.commit_and_queue(item_b.clone(), bytes_b, t2);
        prop_assert_eq!(b_rec.state, CustodyState::Pending);
        let s2 = coord.summary();
        prop_assert_eq!(s2.saved, 0);
        prop_assert_eq!(s2.pending, 2);
        prop_assert_eq!(s2.outbox_len, 2);
        prop_assert_eq!(coord.all_custody().len(), 2);
        prop_assert_eq!(coord.custody_of(&item_a).map(|r| r.state), Some(CustodyState::Pending));
        prop_assert_eq!(coord.custody_of(&item_b).map(|r| r.state), Some(CustodyState::Pending));
        prop_assert_eq!(coord.custody_of(&missing), None);

        // Coordinator JSON round-trip preserves full state.
        let encoded = serde_json::to_vec(&coord)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: HostedGraphSyncCoordinator = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, coord);
    }
}
