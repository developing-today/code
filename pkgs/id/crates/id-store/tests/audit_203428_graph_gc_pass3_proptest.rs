//! Pass-3 property-based audit tests for `id_store::graph_gc`
//! (Refs #10253, #9130).
//!
//! Validates:
//! - `ReferenceIndex` two-phase tombstone lifecycle, retention-policy distance
//!   and age thresholds, revival on fresh reference, `PhysicalDeletionDisabled`
//!   guard on current fences, and `StaleFence` fail-closed refusal after any
//!   intervening mutation.
//! - `PartitionGcBarrier` multi-hold evaluation (`LiveGraphReference`,
//!   `ExplicitPin`, `ActiveMigration`, `LineageSuccessorPending`,
//!   `TombstoneGraceWindow`, `UnacknowledgedReplicaFrontier`) including
//!   monotonic clock regression safety.
//! - `plan_blob_gc_sweep` / `execute_planned_blob_gc_sweep` deduplication-aware
//!   byte reclaim estimation, canonical ordering, and barrier-epoch fencing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use id_store::graph_gc::{
    BlobGcDeletionOutcome, BlobGcError, BlobGcInventoryEntry, BlobGcPin, BlobGcStorage,
    BlobObjectId, GcError, KeepReason, PartitionGcBarrier, PeerReplicaId, PinHoldReason,
    PlanAction, ReferenceIndex, RetentionPolicy, execute_planned_blob_gc_sweep, plan_blob_gc_sweep,
};
use proptest::prelude::*;

fn obj_id(b: u8) -> [u8; 32] {
    [b; 32]
}

fn ref_id(b: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = b;
    out[31] = b.wrapping_mul(7);
    out
}

#[derive(Default)]
struct MockBlobStore {
    entries: RefCell<BTreeMap<BlobObjectId, BlobGcInventoryEntry>>,
}

impl MockBlobStore {
    fn insert(&self, blob_id: BlobObjectId, content_id: [u8; 32], payload_bytes: u64) {
        self.entries.borrow_mut().insert(
            blob_id,
            BlobGcInventoryEntry {
                blob_id,
                content_id,
                payload_bytes,
                has_payload: true,
            },
        );
    }
}

impl BlobGcStorage for MockBlobStore {
    type Error = String;

    fn gc_inventory(&self) -> Result<Vec<BlobGcInventoryEntry>, Self::Error> {
        Ok(self.entries.borrow().values().copied().collect())
    }

    fn gc_store_pins(&self) -> Result<Vec<BlobGcPin>, Self::Error> {
        Ok(Vec::new())
    }

    fn gc_pinned_contents(&self) -> Result<BTreeSet<[u8; 32]>, Self::Error> {
        Ok(BTreeSet::new())
    }

    fn gc_delete_blobs(
        &self,
        collectible: &[BlobObjectId],
        protected_blobs: &BTreeSet<BlobObjectId>,
        protected_contents: &BTreeSet<[u8; 32]>,
    ) -> Result<BlobGcDeletionOutcome, Self::Error> {
        let mut map = self.entries.borrow_mut();
        let mut collected_blobs = Vec::new();
        let mut candidate_contents: BTreeMap<[u8; 32], u64> = BTreeMap::new();

        for blob_id in collectible {
            if protected_blobs.contains(blob_id) {
                continue;
            }
            if let Some(entry) = map.remove(blob_id) {
                collected_blobs.push(*blob_id);
                if entry.has_payload {
                    candidate_contents
                        .entry(entry.content_id)
                        .or_insert(entry.payload_bytes);
                }
            }
        }

        let surviving_contents: BTreeSet<[u8; 32]> = map.values().map(|e| e.content_id).collect();
        let mut payloads_deleted = 0usize;
        let mut bytes_collected = 0u64;
        for (cid, sz) in candidate_contents {
            if !surviving_contents.contains(&cid) && !protected_contents.contains(&cid) {
                payloads_deleted += 1;
                bytes_collected = bytes_collected.saturating_add(sz);
            }
        }

        collected_blobs.sort();
        Ok(BlobGcDeletionOutcome {
            collected_blobs,
            payloads_deleted,
            bytes_collected,
        })
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ReferenceIndex` must enforce two-phase tombstoning, honor retention
    /// age and generation distance, revive tombstoned objects upon new
    /// reference, refuse execution on current fence with
    /// `PhysicalDeletionDisabled`, and reject stale fences with `StaleFence`.
    #[test]
    fn prop_reference_index_fencing_two_phase_tombstone_and_stale_plan_refusal(
        size_bytes in 1u64..=1_000_000u64,
        tombstone_tick in 0u64..=10_000u64,
        min_age in 1u64..=5_000u64,
        extra_ticks in 0u64..=5_000u64,
    ) {
        let mut idx = ReferenceIndex::new();
        let obj = obj_id(1);
        let r1 = ref_id(1);
        let r2 = ref_id(2);

        idx.add_reference(obj, r1, size_bytes, 0);
        assert!(idx.contains(&obj));
        assert!(idx.is_referenced(&obj));
        assert_eq!(idx.total_bytes(), size_bytes);

        // Cannot tombstone while still referenced.
        assert_eq!(
            idx.tombstone(&obj, tombstone_tick),
            Err(GcError::StillReferenced(obj))
        );

        let policy = RetentionPolicy::new(0, min_age);
        let live_plan = idx.plan(&policy, tombstone_tick.saturating_add(min_age));
        assert_eq!(live_plan.entries.len(), 1);
        assert_eq!(live_plan.entries[0].action, PlanAction::Keep(KeepReason::Referenced));

        // Remove last reference -> unreferenced, TombstonePending until tombstoned.
        assert!(idx.remove_reference(&obj, &r1));
        assert!(!idx.is_referenced(&obj));
        let pre_tomb = idx.plan(&policy, tombstone_tick.saturating_add(min_age));
        assert_eq!(
            pre_tomb.entries[0].action,
            PlanAction::Keep(KeepReason::TombstonePending)
        );

        // Tombstone at tombstone_tick.
        idx.tombstone(&obj, tombstone_tick).unwrap();
        assert_eq!(idx.tombstoned_count(), 1);

        // Before min_age elapses -> still TombstonePending.
        let early_tick = tombstone_tick.saturating_add(min_age - 1);
        let early_plan = idx.plan(&policy, early_tick);
        assert_eq!(
            early_plan.entries[0].action,
            PlanAction::Keep(KeepReason::TombstonePending)
        );

        // At or after tombstone_tick + min_age -> Collect.
        let ready_tick = tombstone_tick.saturating_add(min_age).saturating_add(extra_ticks);
        let collect_plan = idx.plan(&policy, ready_tick);
        assert_eq!(collect_plan.collectable(), vec![obj]);
        assert_eq!(collect_plan.collectable_count(), 1);
        assert_eq!(collect_plan.kept_count(), 0);

        // Current fence -> PhysicalDeletionDisabled.
        assert_eq!(idx.execute(&collect_plan), Err(GcError::PhysicalDeletionDisabled));

        // Fresh reference revives object and invalidates collect_plan's fence.
        idx.add_reference(obj, r2, size_bytes, ready_tick);
        assert_eq!(idx.tombstoned_count(), 0);
        assert!(matches!(
            idx.execute(&collect_plan),
            Err(GcError::StaleFence { .. })
        ));
    }

    /// `PartitionGcBarrier::evaluate_pins_for_blob` must hold a blob whenever
    /// any live reference, explicit pin, active migration, pending lineage,
    /// unacknowledged peer frontier, or tombstone grace window (including clock
    /// regression) applies, and clear only once all holds are resolved.
    #[test]
    fn prop_partition_gc_barrier_peer_frontier_grace_window_and_pin_holds(
        grace_ms in 1u64..=10_000u64,
        tomb_ms in 100u64..=50_000u64,
        retraction_epoch in 1u64..=500u64,
    ) {
        let peer = PeerReplicaId::new("peer-alpha").unwrap();
        let mut barrier = PartitionGcBarrier::new(grace_ms, [peer.clone()]);
        let blob = BlobObjectId::from_bytes([9u8; 32]);

        // Live reference blocks tombstoning and holds LiveGraphReference.
        barrier.add_live_reference(blob, "edge-1").unwrap();
        let reasons: BTreeSet<PinHoldReason> = barrier
            .evaluate_pins_for_blob(blob, &[], tomb_ms)
            .into_iter()
            .map(|p| p.reason)
            .collect();
        assert!(reasons.contains(&PinHoldReason::LiveGraphReference));
        assert!(barrier.tombstone_blob(blob, tomb_ms, retraction_epoch).is_err());

        // Remove reference, tombstone, and attach explicit + migration + lineage pins.
        assert!(barrier.remove_live_reference(blob, "edge-1"));
        barrier.tombstone_blob(blob, tomb_ms, retraction_epoch).unwrap();
        barrier.add_explicit_pin(blob, "pin-1").unwrap();
        barrier
            .pin_active_migration("mig-1", blob, None, retraction_epoch)
            .unwrap();
        barrier
            .pin_pending_lineage("lin-1", blob, None, retraction_epoch)
            .unwrap();

        // Clock regression (now < tomb_ms) + lagging peer + all 3 pins.
        let held: BTreeSet<PinHoldReason> = barrier
            .evaluate_pins_for_blob(blob, &[], tomb_ms - 1)
            .into_iter()
            .map(|p| p.reason)
            .collect();
        assert!(held.contains(&PinHoldReason::TombstoneGraceWindow));
        assert!(held.contains(&PinHoldReason::UnacknowledgedReplicaFrontier));
        assert!(held.contains(&PinHoldReason::ExplicitPin));
        assert!(held.contains(&PinHoldReason::ActiveMigration));
        assert!(held.contains(&PinHoldReason::LineageSuccessorPending));

        // Clear all holds and acknowledge peer frontier at retraction_epoch.
        assert!(barrier.remove_explicit_pin(blob, "pin-1"));
        assert!(barrier.release_active_migration("mig-1"));
        assert!(barrier.clear_pending_lineage("lin-1"));
        barrier
            .record_peer_frontier_ack(&peer, retraction_epoch)
            .unwrap();

        // Still held 1ms before grace expires.
        let still_grace = barrier.evaluate_pins_for_blob(blob, &[], tomb_ms + grace_ms - 1);
        assert!(still_grace.iter().any(|p| p.reason == PinHoldReason::TombstoneGraceWindow));

        // Completely clear at tomb_ms + grace_ms.
        let clear = barrier.evaluate_pins_for_blob(blob, &[], tomb_ms + grace_ms);
        assert!(clear.is_empty());
    }

    /// `plan_blob_gc_sweep` and `execute_planned_blob_gc_sweep` must compute
    /// deduplication-aware reclaimable bytes (shared payload is NOT reclaimed
    /// while a retained blob still references it) and reject stale barrier epochs.
    #[test]
    fn prop_blob_gc_sweep_dedup_reclaim_estimate_and_fence_safety(
        shared_size in 1u64..=100_000u64,
        unique_size in 1u64..=100_000u64,
        grace_ms in 10u64..=1_000u64,
    ) {
        let store = MockBlobStore::default();
        let b_kept = BlobObjectId::from_bytes([1u8; 32]);
        let b_dup = BlobObjectId::from_bytes([2u8; 32]);
        let b_unique = BlobObjectId::from_bytes([3u8; 32]);
        let shared_cid = [0xAA; 32];
        let unique_cid = [0xBB; 32];

        store.insert(b_kept, shared_cid, shared_size);
        store.insert(b_dup, shared_cid, shared_size);
        store.insert(b_unique, unique_cid, unique_size);

        let mut barrier = PartitionGcBarrier::solo(grace_ms);
        barrier.add_live_reference(b_kept, "root").unwrap();
        barrier.tombstone_blob(b_dup, 100, 1).unwrap();
        barrier.tombstone_blob(b_unique, 100, 1).unwrap();

        let now = 100u64.saturating_add(grace_ms);
        let plan = plan_blob_gc_sweep(&store, &barrier, now).unwrap();
        assert_eq!(plan.collectible.len(), 2);
        assert_eq!(plan.retained.len(), 1);
        // Only unique_size is reclaimable because b_kept still holds shared_cid.
        assert_eq!(plan.estimated_bytes_reclaimable, unique_size);

        // Mutating the barrier invalidates the plan's fence.
        let mut stale_barrier = barrier.clone();
        stale_barrier.add_explicit_pin(b_kept, "extra").unwrap();
        assert!(matches!(
            execute_planned_blob_gc_sweep(&store, &mut stale_barrier, &plan),
            Err(BlobGcError::StaleSweepPlan { .. })
        ));

        // Executing against the matching barrier reclaims exact unique_size.
        let report = execute_planned_blob_gc_sweep(&store, &mut barrier, &plan).unwrap();
        assert_eq!(report.objects_collected, 2);
        assert_eq!(report.payloads_deleted, 1);
        assert_eq!(report.bytes_collected, unique_size);
        assert_eq!(report.retained_count, 1);
    }
}
