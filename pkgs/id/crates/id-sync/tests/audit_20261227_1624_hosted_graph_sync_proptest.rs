//! Property-based tests for `id_sync::hosted_graph_sync` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers verbatim `CustodyRecord` wire-state serde round-trips and invalid-state
//! rejection, monotonic `HostedGraphSyncCoordinator` custody transitions
//! (`saved -> pending -> accepted -> retained-until`) with non-downgrade
//! guarantees, P2P peer frontier monotonicity, backup-manifest kind isolation,
//! retention commitment guards, and `CustodySummary` count conservation.

use id_core::custody::CustodyState;
use id_sync::hosted_graph_sync::{
    CustodyRecord, HostedGraphSyncCoordinator, SyncDirection, TrackedItemKind,
};
use proptest::prelude::*;

fn arb_ascii_id() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-')], 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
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

fn arb_sync_direction() -> impl Strategy<Value = SyncDirection> {
    prop_oneof![
        Just(SyncDirection::Push),
        Just(SyncDirection::Pull),
        Just(SyncDirection::Both),
    ]
}

proptest! {
    #[test]
    fn custody_record_json_wire_serde_roundtrip(
        item_id in arb_ascii_id(),
        kind in arb_tracked_kind(),
        state in arb_custody_state(),
        retained_until_ms in prop::option::of(any::<u64>()),
        peer_or_host in prop::option::of(arb_ascii_id()),
        updated_at_ms in any::<u64>(),
        last_refusal in prop::option::of(arb_ascii_id()),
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
        let wire = record.wire_state();
        prop_assert_eq!(wire, state.as_wire());

        let encoded = match serde_json::to_string(&record) {
            Ok(json) => json,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        prop_assert!(encoded.contains(wire));

        let decoded: CustodyRecord = match serde_json::from_str(&encoded) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn sync_direction_and_kind_json_roundtrip(
        direction in arb_sync_direction(),
        kind in arb_tracked_kind(),
    ) {
        let dir_json = match serde_json::to_string(&direction) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("dir serialize failed: {err}"))),
        };
        let dir_back: SyncDirection = match serde_json::from_str(&dir_json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("dir deserialize failed: {err}"))),
        };
        prop_assert_eq!(dir_back, direction);

        let kind_json = match serde_json::to_string(&kind) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("kind serialize failed: {err}"))),
        };
        let kind_back: TrackedItemKind = match serde_json::from_str(&kind_json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("kind deserialize failed: {err}"))),
        };
        prop_assert_eq!(kind_back, kind);
    }

    #[test]
    fn graph_event_custody_is_monotonic_and_guards_retention(
        binding_id in arb_ascii_id(),
        item_id in arb_ascii_id(),
        peer_id in arb_ascii_id(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        t0 in 1_u64..=100_000_u64,
        seq1 in 1_u64..=10_000_u64,
        seq2 in 0_u64..=20_000_u64,
        retention_delta in 1_u64..=50_000_u64,
        extension_delta in 1_u64..=50_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new(binding_id.clone(), "https://hosted.example");
        prop_assert_eq!(coord.binding_id(), binding_id.as_str());
        prop_assert_eq!(coord.hosted_url(), "https://hosted.example");
        prop_assert!(coord.last_sync_at_ms().is_none());
        prop_assert!(coord.hosted_heads().is_empty());

        // 1. Local commit starts in Saved.
        let saved = coord.record_local_commit(item_id.clone(), payload.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(coord.pending_count(), 1);

        // Retention before Accepted must fail closed.
        let early_ret = coord.record_retention_commitment(
            &item_id,
            "host-1",
            t0.saturating_add(retention_delta),
            t0,
        );
        prop_assert!(early_ret.is_none());

        // 2. Queue advances Saved -> Pending.
        let queued = match coord.queue_for_sync(&item_id, t0.saturating_add(1)) {
            Some(rec) => rec,
            None => return Err(TestCaseError::fail("queue_for_sync returned None for saved item")),
        };
        prop_assert_eq!(queued.state, CustodyState::Pending);
        prop_assert_eq!(queued.wire_state(), "pending");

        // Idempotent local commit never downgrades Pending back to Saved.
        let recommit = coord.record_local_commit(item_id.clone(), payload, t0.saturating_add(2));
        prop_assert_eq!(recommit.state, CustodyState::Pending);

        // 3. P2P frontier ack advances Pending -> Accepted and keeps max frontier per peer.
        let acked = match coord.record_p2p_frontier_ack(&item_id, peer_id.clone(), seq1, t0.saturating_add(3)) {
            Some(rec) => rec,
            None => return Err(TestCaseError::fail("record_p2p_frontier_ack returned None")),
        };
        prop_assert_eq!(acked.state, CustodyState::Accepted);
        prop_assert_eq!(acked.wire_state(), "accepted");
        let _ = coord.record_p2p_frontier_ack(&item_id, peer_id.clone(), seq2, t0.saturating_add(4));
        prop_assert_eq!(
            coord.p2p_peer_frontiers().get(&peer_id).copied(),
            Some(seq1.max(seq2))
        );

        // 4. Non-future retention commitment fails closed.
        let now_ret = t0.saturating_add(10);
        prop_assert!(coord.record_retention_commitment(&item_id, "host-1", now_ret, now_ret).is_none());
        prop_assert!(coord.record_retention_commitment(&item_id, "host-1", now_ret.saturating_sub(1), now_ret).is_none());

        // Valid future retention advances Accepted -> RetainedUntil and removes from outbox.
        let first_expiry = now_ret.saturating_add(retention_delta);
        let retained = match coord.record_retention_commitment(&item_id, "host-1", first_expiry, now_ret) {
            Some(rec) => rec,
            None => return Err(TestCaseError::fail("valid retention commitment returned None")),
        };
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.wire_state(), "retained-until");
        prop_assert_eq!(retained.retained_until_ms, Some(first_expiry));
        prop_assert_eq!(coord.pending_count(), 0);

        // Downgrading retention expiry fails closed.
        if first_expiry > now_ret.saturating_add(1) {
            let shorter = first_expiry - 1;
            prop_assert!(coord.record_retention_commitment(&item_id, "host-1", shorter, now_ret).is_none());
        }

        // Extending retention expiry succeeds and never downgrades state.
        let extended_expiry = first_expiry.saturating_add(extension_delta);
        if extended_expiry >= first_expiry && extended_expiry > now_ret {
            let extended = coord.record_retention_commitment(&item_id, "host-2", extended_expiry, now_ret);
            prop_assert!(extended.is_some());
        }

        // Summary counts match total tracked records.
        let summary = coord.summary();
        prop_assert_eq!(
            summary.saved + summary.pending + summary.accepted + summary.retained_until,
            coord.all_custody().len()
        );
        prop_assert_eq!(summary.retained_until, 1);
        prop_assert_eq!(summary.outbox_len, 0);
    }

    #[test]
    fn backup_manifest_enforces_kind_isolation_and_custody_progression(
        digest in any::<[u8; 32]>(),
        host in arb_ascii_id(),
        t0 in 1_u64..=100_000_u64,
        retention_delta in 1_u64..=50_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("binding-1", "https://hosted.example");
        let queued = coord.enqueue_backup_manifest(digest, t0);
        prop_assert_eq!(queued.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(queued.state, CustodyState::Pending);
        prop_assert_eq!(coord.pending_count(), 1);

        // GraphEvent-only operations fail closed on BackupManifest items.
        prop_assert!(coord.queue_for_sync(&queued.item_id, t0.saturating_add(1)).is_none());
        prop_assert!(coord.record_p2p_frontier_ack(&queued.item_id, "peer-a", 1, t0.saturating_add(1)).is_none());

        // Accept backup manifest clears outbox.
        let accepted = match coord.mark_backup_manifest_accepted(digest, host.clone(), t0.saturating_add(2)) {
            Some(rec) => rec,
            None => return Err(TestCaseError::fail("mark_backup_manifest_accepted returned None")),
        };
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(coord.pending_count(), 0);
        prop_assert_eq!(coord.custody_of_manifest(&digest), coord.custody_of(&queued.item_id));

        // Wrong expected_kind fails closed without mutation.
        let now_ret = t0.saturating_add(5);
        let expiry = now_ret.saturating_add(retention_delta);
        prop_assert!(
            coord
                .record_retention_commitment_for_kind(
                    &queued.item_id,
                    TrackedItemKind::GraphEvent,
                    host.clone(),
                    expiry,
                    now_ret,
                )
                .is_none()
        );

        // Matching BackupManifest kind succeeds.
        let retained = coord.record_retention_commitment_for_kind(
            &queued.item_id,
            TrackedItemKind::BackupManifest,
            host,
            expiry,
            now_ret,
        );
        prop_assert!(retained.is_some());
        if let Some(rec) = retained {
            prop_assert_eq!(rec.state, CustodyState::RetainedUntil);
            prop_assert_eq!(rec.retained_until_ms, Some(expiry));
        }
    }
}
