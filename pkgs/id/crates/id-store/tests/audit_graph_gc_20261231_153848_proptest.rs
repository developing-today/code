#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::graph_gc`.
//!
//! Covers fenced two-phase `ReferenceIndex` GC planning/execution and
//! partition-safe `PartitionGcBarrier` / `BlobGcStorage` sweep invariants.
//!
//! Refs #10253, #9130, #9137, #9084, #4405.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use id_store::graph_gc::{
    BlobGcBarrierError, BlobGcDeletionOutcome, BlobGcError, BlobGcInventoryEntry, BlobGcPin,
    BlobGcStorage, BlobObjectId, GcError, KeepReason, MAX_GC_LABEL_BYTES,
    MAX_PEER_REPLICA_ID_BYTES, PHYSICAL_DELETION_ENABLED, PartitionGcBarrier, PeerReplicaId,
    PinHoldReason, PlanAction, ReferenceIndex, RetentionPolicy, execute_blob_gc_sweep,
    execute_planned_blob_gc_sweep, plan_blob_gc_sweep,
};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MemBlobStore {
    objects: RefCell<BTreeMap<BlobObjectId, [u8; 32]>>,
    payloads: RefCell<BTreeMap<[u8; 32], Vec<u8>>>,
    pins: RefCell<Vec<BlobGcPin>>,
    pinned_contents: RefCell<BTreeSet<[u8; 32]>>,
}

impl MemBlobStore {
    fn put(&self, blob_id: BlobObjectId, content_id: [u8; 32], payload: Option<Vec<u8>>) {
        self.objects.borrow_mut().insert(blob_id, content_id);
        if let Some(bytes) = payload {
            self.payloads
                .borrow_mut()
                .entry(content_id)
                .or_insert(bytes);
        }
    }

    fn has_blob(&self, blob_id: &BlobObjectId) -> bool {
        self.objects.borrow().contains_key(blob_id)
    }

    fn has_payload(&self, content_id: &[u8; 32]) -> bool {
        self.payloads.borrow().contains_key(content_id)
    }
}

impl BlobGcStorage for MemBlobStore {
    type Error = String;

    fn gc_inventory(&self) -> Result<Vec<BlobGcInventoryEntry>, Self::Error> {
        let payloads = self.payloads.borrow();
        let entries = self
            .objects
            .borrow()
            .iter()
            .map(|(blob_id, content_id)| {
                let payload = payloads.get(content_id);
                let payload_bytes =
                    payload.map_or(0, |bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX));
                BlobGcInventoryEntry {
                    blob_id: *blob_id,
                    content_id: *content_id,
                    payload_bytes,
                    has_payload: payload.is_some(),
                }
            })
            .collect();
        Ok(entries)
    }

    fn gc_store_pins(&self) -> Result<Vec<BlobGcPin>, Self::Error> {
        Ok(self.pins.borrow().clone())
    }

    fn gc_pinned_contents(&self) -> Result<BTreeSet<[u8; 32]>, Self::Error> {
        Ok(self.pinned_contents.borrow().clone())
    }

    fn gc_delete_blobs(
        &self,
        collectible: &[BlobObjectId],
        protected_blobs: &BTreeSet<BlobObjectId>,
        protected_contents: &BTreeSet<[u8; 32]>,
    ) -> Result<BlobGcDeletionOutcome, Self::Error> {
        let mut objects = self.objects.borrow_mut();
        let mut payloads = self.payloads.borrow_mut();
        let mut collected_blobs = Vec::new();
        let mut candidate_contents = BTreeSet::new();

        for blob_id in collectible {
            if protected_blobs.contains(blob_id) {
                continue;
            }
            if let Some(content_id) = objects.remove(blob_id) {
                collected_blobs.push(*blob_id);
                candidate_contents.insert(content_id);
            }
        }
        collected_blobs.sort();

        let surviving_contents: BTreeSet<[u8; 32]> = objects.values().copied().collect();
        let mut payloads_deleted = 0usize;
        let mut bytes_collected = 0u64;
        for content_id in candidate_contents {
            if surviving_contents.contains(&content_id) || protected_contents.contains(&content_id)
            {
                continue;
            }
            if let Some(removed) = payloads.remove(&content_id) {
                payloads_deleted = payloads_deleted.saturating_add(1);
                let len_u64 = u64::try_from(removed.len()).unwrap_or(u64::MAX);
                bytes_collected = bytes_collected.saturating_add(len_u64);
            }
        }

        Ok(BlobGcDeletionOutcome {
            collected_blobs,
            payloads_deleted,
            bytes_collected,
        })
    }
}

const fn id_from_seed(seed: u8, tag: u8) -> [u8; 32] {
    let mut bytes = [0u8; 32];
    bytes[0] = tag;
    bytes[31] = seed;
    bytes
}

proptest! {
    #[test]
    fn reference_index_tombstone_resurrection_and_plan_counts(
        seeds in prop::collection::vec(1u8..=40u8, 1..12),
        size_a in 0u64..=u64::MAX,
        size_b in 0u64..=u64::MAX,
        mark_tick in 0u64..10_000u64,
        plan_tick in 0u64..20_000u64,
    ) {
        prop_assert!(!PHYSICAL_DELETION_ENABLED);

        let mut index = ReferenceIndex::new();
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.object_count(), 0);
        prop_assert_eq!(index.tombstoned_count(), 0);
        prop_assert_eq!(index.total_bytes(), 0);

        let mut unique_objects = BTreeSet::new();
        for (i, seed) in seeds.iter().enumerate() {
            let obj = id_from_seed(*seed, 0x10);
            let ref_id = id_from_seed(*seed, 0x20);
            let sz = if i % 2 == 0 { size_a } else { size_b };
            let prev_gen = index.fence().index_generation;
            let next_gen = index.add_reference(obj, ref_id, sz, mark_tick);
            prop_assert_eq!(next_gen, prev_gen + 1);
            unique_objects.insert(obj);
            prop_assert!(index.contains(&obj));
            prop_assert!(index.is_referenced(&obj));
            prop_assert_eq!(
                index.tombstone(&obj, mark_tick),
                Err(GcError::StillReferenced(obj))
            );
        }

        prop_assert_eq!(index.object_count(), unique_objects.len());

        // Tombstone unknown object fails closed.
        let unknown = id_from_seed(255, 0xFF);
        prop_assert_eq!(
            index.tombstone(&unknown, mark_tick),
            Err(GcError::UnknownObject(unknown))
        );

        // Unreference and tombstone every tracked object.
        for obj in &unique_objects {
            let ref_id = id_from_seed(obj[31], 0x20);
            prop_assert!(index.remove_reference(obj, &ref_id));
            prop_assert!(!index.is_referenced(obj));
            let fence_res = index.tombstone(obj, mark_tick);
            prop_assert!(fence_res.is_ok());
        }
        prop_assert_eq!(index.tombstoned_count(), unique_objects.len());

        let policy = RetentionPolicy::new(0, 0);
        let plan = index.plan(&policy, plan_tick);
        prop_assert_eq!(plan.entries.len(), index.object_count());
        prop_assert_eq!(
            plan.collectable_count().saturating_add(plan.kept_count()),
            plan.entries.len()
        );
        prop_assert_eq!(plan.collectable().len(), plan.collectable_count());
        prop_assert_eq!(plan.fence, index.fence());

        // Current fence refuses with PhysicalDeletionDisabled.
        prop_assert_eq!(index.execute(&plan), Err(GcError::PhysicalDeletionDisabled));

        // Resurrecting the first object clears its tombstone and invalidates the plan fence.
        if let Some(first_obj) = unique_objects.iter().next().copied() {
            let fresh_ref = id_from_seed(first_obj[31], 0x30);
            index.add_reference(first_obj, fresh_ref, 128, plan_tick);
            prop_assert_eq!(index.tombstoned_count(), unique_objects.len().saturating_sub(1));
            match index.execute(&plan) {
                Err(GcError::StaleFence { presented, current }) => {
                    prop_assert_eq!(presented, plan.fence);
                    prop_assert_eq!(current, index.fence());
                    prop_assert_ne!(presented, current);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected StaleFence after resurrection, got {other:?}"
                    )));
                }
            }
        }
    }

    #[test]
    fn reference_index_retention_policy_thresholds_and_clock_regression(
        mark_tick in 10u64..10_000u64,
        min_age in 1u64..5_000u64,
        min_gens in 0u64..5u64,
        pin_offset in 0u64..2_000u64,
        extra_mutations in 0u64..6u64,
    ) {
        let mut index = ReferenceIndex::new();
        let obj = id_from_seed(1, 0x01);
        let r1 = id_from_seed(1, 0x02);
        index.add_reference(obj, r1, 64, 0);
        prop_assert!(index.remove_reference(&obj, &r1));
        prop_assert!(index.tombstone(&obj, mark_tick).is_ok());

        let pin_until = mark_tick.saturating_add(pin_offset);
        prop_assert!(index.retain_until(&obj, pin_until));

        // Advance index_generation via unrelated object mutations.
        let bystander = id_from_seed(2, 0x01);
        for i in 0..extra_mutations {
            let b_ref = id_from_seed(u8::try_from(i).unwrap_or(0), 0x09);
            index.add_reference(bystander, b_ref, 16, mark_tick);
        }

        let policy = RetentionPolicy::new(min_gens, min_age);

        // Regressed tick (< mark_tick) never collects when min_age >= 1.
        let regressed_plan = index.plan(&policy, mark_tick.saturating_sub(1));
        prop_assert!(!regressed_plan.collectable().contains(&obj));

        // At pin_until - 1 (when pin_until > 0), RetainedByPolicy protects obj.
        if pin_until > 0 {
            let pinned_plan = index.plan(&policy, pin_until - 1);
            let entry = pinned_plan.entries.iter().find(|e| e.object == obj);
            prop_assert!(entry.is_some());
            if let Some(row) = entry {
                prop_assert_eq!(row.action, PlanAction::Keep(KeepReason::RetainedByPolicy));
            }
        }

        // At exact threshold tick where both pin expired and age >= min_age.
        let mature_tick = mark_tick.saturating_add(min_age).max(pin_until);
        let gens_after_tombstone = extra_mutations.saturating_add(u64::from(pin_until > 0));
        let mature_plan = index.plan(&policy, mature_tick);
        let is_collectable = mature_plan.collectable().contains(&obj);
        prop_assert_eq!(is_collectable, gens_after_tombstone >= min_gens);
    }

    #[test]
    fn blob_object_id_roundtrip_and_hex_invariants(bytes in any::<[u8; 32]>()) {
        let blob_id = BlobObjectId::from_bytes(bytes);
        prop_assert_eq!(blob_id.as_bytes(), &bytes);

        let envelope_id = blob_id.to_envelope_id();
        let roundtripped = BlobObjectId::from_envelope_id(envelope_id);
        prop_assert_eq!(roundtripped, Ok(blob_id));

        let hex = blob_id.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(format!("{blob_id}"), hex);
    }

    #[test]
    fn peer_replica_id_and_gc_label_validation_boundaries(
        ctrl in prop_oneof![0x00u8..0x20u8, Just(0x7fu8)],
        valid_len in 1usize..=MAX_PEER_REPLICA_ID_BYTES,
        over_peer in (MAX_PEER_REPLICA_ID_BYTES + 1)..=(MAX_PEER_REPLICA_ID_BYTES + 32),
        over_label in (MAX_GC_LABEL_BYTES + 1)..=(MAX_GC_LABEL_BYTES + 32),
    ) {
        prop_assert_eq!(PeerReplicaId::new(""), Err(BlobGcBarrierError::InvalidPeerId));
        prop_assert_eq!(PeerReplicaId::new("   "), Err(BlobGcBarrierError::InvalidPeerId));
        prop_assert_eq!(
            PeerReplicaId::new("a".repeat(over_peer)),
            Err(BlobGcBarrierError::InvalidPeerId)
        );
        let mut with_ctrl = String::from("peer");
        with_ctrl.push(char::from(ctrl));
        prop_assert_eq!(PeerReplicaId::new(with_ctrl), Err(BlobGcBarrierError::InvalidPeerId));

        let valid_peer_str = "p".repeat(valid_len);
        let peer = PeerReplicaId::new(valid_peer_str.clone());
        prop_assert!(peer.is_ok());
        if let Ok(p) = peer {
            prop_assert_eq!(p.as_str(), valid_peer_str.as_str());
        }

        let mut barrier = PartitionGcBarrier::solo(100);
        let blob = BlobObjectId::from_bytes(id_from_seed(7, 0x77));
        prop_assert_eq!(
            barrier.add_explicit_pin(blob, ""),
            Err(BlobGcBarrierError::InvalidLabel)
        );
        prop_assert_eq!(
            barrier.add_explicit_pin(blob, "   "),
            Err(BlobGcBarrierError::InvalidLabel)
        );
        prop_assert_eq!(
            barrier.add_explicit_pin(blob, "x".repeat(over_label)),
            Err(BlobGcBarrierError::InvalidLabel)
        );
        let mut label_ctrl = String::from("pin");
        label_ctrl.push(char::from(ctrl));
        prop_assert_eq!(
            barrier.add_explicit_pin(blob, label_ctrl),
            Err(BlobGcBarrierError::InvalidLabel)
        );
        prop_assert!(barrier.add_explicit_pin(blob, "x".repeat(MAX_GC_LABEL_BYTES)).is_ok());
    }

    #[test]
    fn barrier_peer_frontier_monotonicity_and_unknown_peer_rejection(
        acks in prop::collection::vec(0u64..1_000u64, 1..20),
    ) {
        let peer_a = match PeerReplicaId::new("replica-a") {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected peer err: {err}"))),
        };
        let unknown = match PeerReplicaId::new("replica-unknown") {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected peer err: {err}"))),
        };

        let mut barrier = PartitionGcBarrier::new(500, [peer_a.clone()]);
        prop_assert_eq!(
            barrier.record_peer_frontier_ack(&unknown, 1),
            Err(BlobGcBarrierError::UnknownPeer(unknown))
        );

        let mut high_water: Option<u64> = None;
        for reported in acks {
            let epoch_before = barrier.barrier_epoch();
            let res = barrier.record_peer_frontier_ack(&peer_a, reported);
            match high_water {
                Some(current) if reported < current => {
                    prop_assert_eq!(
                        res,
                        Err(BlobGcBarrierError::PeerEpochRegression {
                            peer: peer_a.clone(),
                            current,
                            reported,
                        })
                    );
                    prop_assert_eq!(barrier.barrier_epoch(), epoch_before);
                    prop_assert_eq!(barrier.peer_acked_epoch(&peer_a), Some(current));
                }
                Some(current) if reported == current => {
                    prop_assert_eq!(res, Ok(()));
                    prop_assert_eq!(barrier.barrier_epoch(), epoch_before);
                    prop_assert_eq!(barrier.peer_acked_epoch(&peer_a), Some(current));
                }
                _ => {
                    prop_assert_eq!(res, Ok(()));
                    prop_assert_eq!(barrier.barrier_epoch(), epoch_before.saturating_add(1));
                    prop_assert_eq!(barrier.peer_acked_epoch(&peer_a), Some(reported));
                    high_water = Some(reported);
                }
            }
        }
    }

    #[test]
    fn barrier_tombstone_max_tightening_and_resurrection(
        pairs in prop::collection::vec((0u64..100_000u64, 0u64..1_000u64), 1..12),
    ) {
        let blob = BlobObjectId::from_bytes(id_from_seed(9, 0x99));
        let mut barrier = PartitionGcBarrier::solo(250);

        prop_assert!(barrier.add_live_reference(blob, "edge-1").is_ok());
        prop_assert_eq!(
            barrier.tombstone_blob(blob, 100, 1),
            Err(BlobGcBarrierError::BlobStillReferenced(blob))
        );
        prop_assert!(barrier.remove_live_reference(blob, "edge-1"));
        prop_assert!(!barrier.has_live_reference(&blob));

        let mut max_ms = 0u64;
        let mut max_ep = 0u64;
        for (idx, (ms, ep)) in pairs.iter().copied().enumerate() {
            prop_assert!(barrier.tombstone_blob(blob, ms, ep).is_ok());
            if idx == 0 {
                max_ms = ms;
                max_ep = ep;
            } else {
                max_ms = max_ms.max(ms);
                max_ep = max_ep.max(ep);
            }
            let ts = barrier.tombstone_of(&blob);
            prop_assert!(ts.is_some());
            if let Some(meta) = ts {
                prop_assert_eq!(meta.tombstoned_at_ms, max_ms);
                prop_assert_eq!(meta.retraction_epoch, max_ep);
            }
        }

        // Adding a live reference resurrects the blob and removes the tombstone.
        prop_assert!(barrier.add_live_reference(blob, "edge-resurrect").is_ok());
        prop_assert!(barrier.tombstone_of(&blob).is_none());
    }

    #[test]
    fn barrier_evaluate_pins_clock_regression_and_no_short_circuit(
        tombstoned_at in 1u64..50_000u64,
        regress_delta in 1u64..50_000u64,
        retraction_epoch in 1u64..500u64,
    ) {
        let peer = match PeerReplicaId::new("peer-lagging") {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected peer err: {err}"))),
        };
        let blob = BlobObjectId::from_bytes(id_from_seed(3, 0xAA));
        // Even with grace == 0, clock regression must fail closed.
        let mut barrier = PartitionGcBarrier::new(0, [peer]);
        prop_assert!(barrier.tombstone_blob(blob, tombstoned_at, retraction_epoch).is_ok());
        prop_assert!(barrier.add_explicit_pin(blob, "lease-1").is_ok());
        prop_assert!(barrier.pin_active_migration("mig-1", blob, None, retraction_epoch).is_ok());
        prop_assert!(barrier.pin_pending_lineage("lin-1", blob, None, retraction_epoch).is_ok());

        let regressed_now = tombstoned_at.saturating_sub(regress_delta.min(tombstoned_at));
        let pins = barrier.evaluate_pins_for_blob(blob, &[], regressed_now);
        let reasons: BTreeSet<PinHoldReason> = pins.iter().map(|p| p.reason).collect();

        prop_assert!(reasons.contains(&PinHoldReason::ExplicitPin));
        prop_assert!(reasons.contains(&PinHoldReason::ActiveMigration));
        prop_assert!(reasons.contains(&PinHoldReason::LineageSuccessorPending));
        prop_assert!(reasons.contains(&PinHoldReason::TombstoneGraceWindow));
        prop_assert!(reasons.contains(&PinHoldReason::UnacknowledgedReplicaFrontier));

        let has_clock_regression = pins.iter().any(|p| {
            p.reason == PinHoldReason::TombstoneGraceWindow && p.holder == "clock-regression"
        });
        prop_assert!(has_clock_regression);

        // Pins must be strictly sorted and deduplicated.
        let mut sorted = pins.clone();
        sorted.sort();
        sorted.dedup();
        prop_assert_eq!(pins, sorted);
    }

    #[test]
    fn blob_gc_sweep_dedup_byte_accounting_and_shared_content_protection(
        shared_len in 1usize..256usize,
        unique_len in 1usize..256usize,
        grace_ms in 0u64..1_000u64,
        tombstone_ms in 0u64..10_000u64,
        pin_unique_content in any::<bool>(),
    ) {
        let store = MemBlobStore::default();
        let c_shared = id_from_seed(1, 0xC0);
        let c_unique = id_from_seed(2, 0xC0);

        let b_retained = BlobObjectId::from_bytes(id_from_seed(1, 0xB0));
        let b_collect_shared = BlobObjectId::from_bytes(id_from_seed(2, 0xB0));
        let b_collect_u1 = BlobObjectId::from_bytes(id_from_seed(3, 0xB0));
        let b_collect_u2 = BlobObjectId::from_bytes(id_from_seed(4, 0xB0));

        store.put(b_retained, c_shared, Some(vec![0x11; shared_len]));
        store.put(b_collect_shared, c_shared, Some(vec![0x11; shared_len]));
        store.put(b_collect_u1, c_unique, Some(vec![0x22; unique_len]));
        store.put(b_collect_u2, c_unique, Some(vec![0x22; unique_len]));

        if pin_unique_content {
            store.pinned_contents.borrow_mut().insert(c_unique);
        }

        let mut barrier = PartitionGcBarrier::solo(grace_ms);
        prop_assert!(barrier.add_live_reference(b_retained, "root").is_ok());
        prop_assert!(barrier.tombstone_blob(b_collect_shared, tombstone_ms, 1).is_ok());
        prop_assert!(barrier.tombstone_blob(b_collect_u1, tombstone_ms, 1).is_ok());
        prop_assert!(barrier.tombstone_blob(b_collect_u2, tombstone_ms, 1).is_ok());

        let now = tombstone_ms.saturating_add(grace_ms);
        let plan = match plan_blob_gc_sweep(&store, &barrier, now) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("plan failed: {err}"))),
        };

        prop_assert_eq!(plan.collectible.len(), 3);
        prop_assert_eq!(plan.retained.len(), 1);
        prop_assert_eq!(plan.retained[0].blob_id, b_retained);

        // Shared content with retained blob has 0 reclaimable bytes.
        let shared_entry = plan.collectible.iter().find(|e| e.blob_id == b_collect_shared);
        prop_assert!(shared_entry.is_some());
        if let Some(entry) = shared_entry {
            prop_assert_eq!(entry.reclaimable_payload_bytes, 0);
        }

        // Deduplicated estimate counts c_unique at most once (0 if content-pinned).
        let expected_bytes = if pin_unique_content {
            0u64
        } else {
            u64::try_from(unique_len).unwrap_or(u64::MAX)
        };
        prop_assert_eq!(plan.estimated_bytes_reclaimable, expected_bytes);

        let report = match execute_blob_gc_sweep(&store, &mut barrier, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("sweep failed: {err}"))),
        };
        prop_assert_eq!(report.objects_collected, 3);
        prop_assert_eq!(report.bytes_collected, expected_bytes);
        prop_assert_eq!(report.payloads_deleted, usize::from(!pin_unique_content));
        prop_assert!(store.has_blob(&b_retained));
        prop_assert!(store.has_payload(&c_shared));
        prop_assert_eq!(store.has_payload(&c_unique), pin_unique_content);
        prop_assert!(barrier.tombstone_of(&b_collect_shared).is_none());
        prop_assert!(barrier.tombstone_of(&b_collect_u1).is_none());
        prop_assert!(barrier.tombstone_of(&b_collect_u2).is_none());
    }

    #[test]
    fn blob_gc_sweep_stale_plan_and_concurrent_store_pin_abort(
        tombstone_ms in 0u64..10_000u64,
        grace_ms in 0u64..1_000u64,
        payload_len in 1usize..128usize,
    ) {
        let store = MemBlobStore::default();
        let blob = BlobObjectId::from_bytes(id_from_seed(5, 0xD0));
        let content = id_from_seed(5, 0xE0);
        store.put(blob, content, Some(vec![0x55; payload_len]));

        let mut barrier = PartitionGcBarrier::solo(grace_ms);
        prop_assert!(barrier.tombstone_blob(blob, tombstone_ms, 1).is_ok());

        let now = tombstone_ms.saturating_add(grace_ms);
        let plan = match plan_blob_gc_sweep(&store, &barrier, now) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("plan failed: {err}"))),
        };
        prop_assert_eq!(plan.collectible.len(), 1);

        // Concurrent storage pin inserted after planning must abort execution.
        store.pins.borrow_mut().push(BlobGcPin {
            blob_id: blob,
            reason: PinHoldReason::ExplicitPin,
            holder: "concurrent-store-pin".to_owned(),
            required_epoch: None,
            hold_until_mono_ms: None,
        });
        match execute_planned_blob_gc_sweep(&store, &mut barrier, &plan) {
            Err(BlobGcError::ConcurrentStoreChange { blob_id }) => {
                prop_assert_eq!(blob_id, blob);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected ConcurrentStoreChange, got {other:?}"
                )));
            }
        }
        prop_assert!(store.has_blob(&blob));
        store.pins.borrow_mut().clear();

        // Barrier mutation after planning must abort with StaleSweepPlan.
        let other_blob = BlobObjectId::from_bytes(id_from_seed(6, 0xD0));
        prop_assert!(barrier.add_explicit_pin(other_blob, "unrelated").is_ok());
        match execute_planned_blob_gc_sweep(&store, &mut barrier, &plan) {
            Err(BlobGcError::StaleSweepPlan {
                presented_epoch,
                current_epoch,
            }) => {
                prop_assert_eq!(presented_epoch, plan.barrier_epoch);
                prop_assert_eq!(current_epoch, barrier.barrier_epoch());
                prop_assert_ne!(presented_epoch, current_epoch);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleSweepPlan, got {other:?}"
                )));
            }
        }
        prop_assert!(store.has_blob(&blob));
    }

    #[test]
    fn blob_gc_sweep_report_accounting_and_noop_epoch_stability(
        retained_count in 1usize..6usize,
        grace_ms in 10u64..1_000u64,
    ) {
        let store = MemBlobStore::default();
        let mut barrier = PartitionGcBarrier::solo(grace_ms);

        for i in 0..retained_count {
            let seed = u8::try_from(i.saturating_add(1)).unwrap_or(1);
            let blob = BlobObjectId::from_bytes(id_from_seed(seed, 0xF0));
            let content = id_from_seed(seed, 0xF1);
            store.put(blob, content, Some(vec![seed; 32]));
            if i % 2 == 0 {
                let label = format!("ref-{i}");
                prop_assert!(barrier.add_live_reference(blob, label).is_ok());
            } else {
                let label = format!("pin-{i}");
                prop_assert!(barrier.add_explicit_pin(blob, label).is_ok());
            }
        }

        let epoch_before = barrier.barrier_epoch();
        let report = match execute_blob_gc_sweep(&store, &mut barrier, 100) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("sweep failed: {err}"))),
        };

        prop_assert_eq!(report.objects_collected, 0);
        prop_assert_eq!(report.collected_blobs.len(), 0);
        prop_assert_eq!(report.payloads_deleted, 0);
        prop_assert_eq!(report.bytes_collected, 0);
        prop_assert_eq!(report.retained_count, retained_count);
        prop_assert_eq!(report.retained.len(), retained_count);
        // No blobs collected => barrier_epoch must remain unchanged.
        prop_assert_eq!(barrier.barrier_epoch(), epoch_before);
        // Every retained blob is untombstoned, so TombstoneGraceWindow count == retained_count.
        prop_assert_eq!(
            report.retained_by_reason.get(&PinHoldReason::TombstoneGraceWindow).copied(),
            Some(retained_count)
        );
    }
}
