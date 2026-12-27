#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::graph_gc` covering fenced
//! `ReferenceIndex` two-phase tombstone/retention invariants and `IDEA-0519`
//! `PartitionGcBarrier` monotonic grace window, peer frontier, migration pin,
//! and deduplication-aware sweep invariants.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use id_store::graph_gc::{
    BlobGcBarrierError, BlobGcDeletionOutcome, BlobGcError, BlobGcInventoryEntry, BlobGcPin,
    BlobGcStorage, BlobObjectId, GcError, KeepReason, PHYSICAL_DELETION_ENABLED,
    PartitionGcBarrier, PeerReplicaId, PinHoldReason, PlanAction, ReferenceIndex, RetentionPolicy,
    execute_blob_gc_sweep, execute_planned_blob_gc_sweep, plan_blob_gc_sweep,
};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MemGcStore {
    blobs: Mutex<BTreeMap<BlobObjectId, BlobGcInventoryEntry>>,
    store_pins: Mutex<Vec<BlobGcPin>>,
    pinned_contents: Mutex<BTreeSet<[u8; 32]>>,
}

impl MemGcStore {
    fn insert(&self, entry: BlobGcInventoryEntry) {
        self.blobs.lock().unwrap().insert(entry.blob_id, entry);
    }
}

impl BlobGcStorage for MemGcStore {
    type Error = String;

    fn gc_inventory(&self) -> Result<Vec<BlobGcInventoryEntry>, Self::Error> {
        Ok(self.blobs.lock().unwrap().values().copied().collect())
    }

    fn gc_store_pins(&self) -> Result<Vec<BlobGcPin>, Self::Error> {
        Ok(self.store_pins.lock().unwrap().clone())
    }

    fn gc_pinned_contents(&self) -> Result<BTreeSet<[u8; 32]>, Self::Error> {
        Ok(self.pinned_contents.lock().unwrap().clone())
    }

    fn gc_delete_blobs(
        &self,
        collectible: &[BlobObjectId],
        protected_blobs: &BTreeSet<BlobObjectId>,
        protected_contents: &BTreeSet<[u8; 32]>,
    ) -> Result<BlobGcDeletionOutcome, Self::Error> {
        let mut blobs = self.blobs.lock().unwrap();
        let mut collected_blobs = Vec::new();
        let mut deleted_contents = BTreeSet::new();
        let mut bytes_collected = 0u64;

        for id in collectible {
            if protected_blobs.contains(id) {
                continue;
            }
            if let Some(entry) = blobs.remove(id) {
                collected_blobs.push(*id);
                if entry.has_payload
                    && !protected_contents.contains(&entry.content_id)
                    && deleted_contents.insert(entry.content_id)
                {
                    bytes_collected = bytes_collected.saturating_add(entry.payload_bytes);
                }
            }
        }
        collected_blobs.sort();
        Ok(BlobGcDeletionOutcome {
            collected_blobs,
            payloads_deleted: deleted_contents.len(),
            bytes_collected,
        })
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn reference_index_fencing_and_two_phase_tombstone_invariants(
        obj_a in prop::array::uniform32(any::<u8>()),
        obj_b in prop::array::uniform32(any::<u8>()),
        ref_a in prop::array::uniform32(any::<u8>()),
        ref_b in prop::array::uniform32(any::<u8>()),
        size_a in 1u64..100_000,
        size_b in 1u64..100_000,
        min_age in 1u64..500,
        mark_tick in 10u64..1000,
    ) {
        prop_assume!(obj_a != obj_b);
        let mut idx = ReferenceIndex::new();
        idx.add_reference(obj_a, ref_a, size_a, mark_tick);
        idx.add_reference(obj_b, ref_b, size_b, mark_tick);
        prop_assert_eq!(idx.total_bytes(), size_a.saturating_add(size_b));

        // Tombstoning a referenced object must fail with StillReferenced.
        prop_assert_eq!(idx.tombstone(&obj_a, mark_tick), Err(GcError::StillReferenced(obj_a)));

        // Remove ref_a, tombstone obj_a, then plan before and after grace age.
        prop_assert!(idx.remove_reference(&obj_a, &ref_a));
        let fence_after_tomb = idx.tombstone(&obj_a, mark_tick).unwrap();
        prop_assert_eq!(idx.tombstoned_count(), 1);

        let policy = RetentionPolicy::new(0, min_age);
        let early_plan = idx.plan(&policy, mark_tick.saturating_add(min_age - 1));
        prop_assert!(early_plan.collectable().is_empty());

        let ready_plan = idx.plan(&policy, mark_tick.saturating_add(min_age));
        prop_assert_eq!(ready_plan.fence, fence_after_tomb);
        prop_assert_eq!(ready_plan.collectable(), vec![obj_a]);

        // Physical deletion stays disabled on current fence.
        prop_assert!(!PHYSICAL_DELETION_ENABLED);
        prop_assert_eq!(idx.execute(&ready_plan), Err(GcError::PhysicalDeletionDisabled));

        // Mutating the index invalidates the earlier plan's fence with StaleFence.
        idx.retain_until(&obj_b, mark_tick.saturating_add(min_age).saturating_add(10));
        prop_assert!(matches!(idx.execute(&ready_plan), Err(GcError::StaleFence { .. })), "expected StaleFence");

        // Resurrection via add_reference clears tombstone and marks Referenced.
        idx.add_reference(obj_a, ref_a, size_a, mark_tick.saturating_add(min_age));
        prop_assert_eq!(idx.tombstoned_count(), 0);
        let resurrected = idx.plan(&policy, mark_tick.saturating_add(min_age));
        let entry_a = resurrected.entries.iter().find(|e| e.object == obj_a).unwrap();
        prop_assert_eq!(entry_a.action, PlanAction::Keep(KeepReason::Referenced));
    }

    #[test]
    fn partition_barrier_fails_closed_on_clock_regression_and_lagging_peers(
        raw_blob in prop::array::uniform32(any::<u8>()),
        grace_ms in 0u64..1000,
        tomb_ms in 10u64..10_000,
        retraction_epoch in 1u64..500,
    ) {
        let blob_id = BlobObjectId::from_bytes(raw_blob);
        let peer = PeerReplicaId::new("peer-east-1").unwrap();
        let mut barrier = PartitionGcBarrier::new(grace_ms, [peer.clone()]);

        barrier.tombstone_blob(blob_id, tomb_ms, retraction_epoch).unwrap();

        // Clock regression ALWAYS fails closed, even when grace_ms == 0.
        let regressed = barrier.evaluate_pins_for_blob(blob_id, &[], tomb_ms - 1);
        prop_assert!(regressed.iter().any(|p| p.reason == PinHoldReason::TombstoneGraceWindow));

        // Lagging peer holds UnacknowledgedReplicaFrontier.
        barrier.record_peer_frontier_ack(&peer, retraction_epoch - 1).unwrap();
        let after_grace = tomb_ms.saturating_add(grace_ms);
        let lagging = barrier.evaluate_pins_for_blob(blob_id, &[], after_grace);
        prop_assert!(lagging.iter().any(|p| p.reason == PinHoldReason::UnacknowledgedReplicaFrontier));

        // Backward peer epoch regression must fail closed.
        if retraction_epoch > 1 {
            let reg_err = barrier.record_peer_frontier_ack(&peer, retraction_epoch - 2).unwrap_err();
            prop_assert!(matches!(reg_err, BlobGcBarrierError::PeerEpochRegression { .. }), "expected PeerEpochRegression");
        }

        // Once peer catches up to retraction_epoch and grace has elapsed, pins are empty.
        barrier.record_peer_frontier_ack(&peer, retraction_epoch).unwrap();
        prop_assert!(barrier.evaluate_pins_for_blob(blob_id, &[], after_grace).is_empty());
    }

    #[test]
    fn sweep_deduplicates_shared_content_and_rejects_stale_plan(
        raw_collect in prop::array::uniform32(any::<u8>()),
        raw_retain in prop::array::uniform32(any::<u8>()),
        shared_content in prop::array::uniform32(any::<u8>()),
        payload_bytes in 1u64..65_536,
        grace_ms in 1u64..100,
    ) {
        prop_assume!(raw_collect != raw_retain);
        let b_collect = BlobObjectId::from_bytes(raw_collect);
        let b_retain = BlobObjectId::from_bytes(raw_retain);

        let store = MemGcStore::default();
        store.insert(BlobGcInventoryEntry {
            blob_id: b_collect,
            content_id: shared_content,
            payload_bytes,
            has_payload: true,
        });
        store.insert(BlobGcInventoryEntry {
            blob_id: b_retain,
            content_id: shared_content,
            payload_bytes,
            has_payload: true,
        });

        let mut barrier = PartitionGcBarrier::solo(grace_ms);
        barrier.tombstone_blob(b_collect, 100, 1).unwrap();
        barrier.add_live_reference(b_retain, "root-ref").unwrap();

        let now = 100u64.saturating_add(grace_ms);
        let plan = plan_blob_gc_sweep(&store, &barrier, now).unwrap();
        prop_assert_eq!(plan.collectible.len(), 1);
        prop_assert_eq!(plan.collectible[0].blob_id, b_collect);
        // Shared content with retained blob must yield 0 reclaimable payload bytes.
        prop_assert_eq!(plan.estimated_bytes_reclaimable, 0);

        // Mutating barrier invalidates the plan with StaleSweepPlan.
        barrier.add_explicit_pin(b_retain, "extra-pin").unwrap();
        let stale = execute_planned_blob_gc_sweep(&store, &mut barrier, &plan).unwrap_err();
        prop_assert!(matches!(stale, BlobGcError::StaleSweepPlan { .. }), "expected StaleSweepPlan");

        // Fresh sweep deletes b_collect without freeing the shared payload.
        let report = execute_blob_gc_sweep(&store, &mut barrier, now).unwrap();
        prop_assert_eq!(report.collected_blobs, vec![b_collect]);
        prop_assert_eq!(report.payloads_deleted, 0);
        prop_assert_eq!(report.bytes_collected, 0);
        prop_assert_eq!(report.retained_count, 1);
    }
}
