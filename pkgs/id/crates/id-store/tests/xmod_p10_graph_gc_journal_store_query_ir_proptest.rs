//! Cross-module property-based integration tests for `graph_gc`,
//! `graph_journal_store`, and `graph_query_ir` (Refs #4405).
//!
//! Validates:
//! - [`ReferenceIndex`] reference protection, retention-window protection,
//!   tombstone fencing (`GcError::StillReferenced` and `GcError::StaleFence`),
//!   and generation monotonicity across `add_reference` / `remove_reference` /
//!   `tombstone` / `execute`.
//! - [`PartitionGcBarrier`] explicit pin / live-reference / grace-period
//!   hold invariants for blob GC planning.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::graph_gc::{
    BlobObjectId, GcError, KeepReason, PartitionGcBarrier, PeerReplicaId, PlanAction,
    ReferenceIndex, RetentionPolicy,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A live reference must always keep an object out of collectable plans and
    /// refuse `tombstone` with `GcError::StillReferenced`; once unreferenced and
    /// tombstoned, a stale fence must be rejected with `GcError::StaleFence`.
    #[test]
    fn prop_reference_index_fencing_and_retention_invariants(
        obj_byte in 1u8..=200u8,
        ref_byte in 1u8..=200u8,
        retention_ticks in 1u64..=1_000u64,
        tombstone_tick in 10u64..=5_000u64,
        extra_ticks in 0u64..=2_000u64,
    ) {
        let obj = [obj_byte; 32];
        let reff = [ref_byte; 32];
        let policy = RetentionPolicy::new(retention_ticks, 0);

        let mut index = ReferenceIndex::new();
        let f0 = index.fence();
        index.add_reference(obj, reff, 10, 0);
        prop_assert!(index.is_referenced(&obj), "assertion failed");
        prop_assert!(index.fence().index_generation > f0.index_generation, "assertion failed");

        // Live reference prevents tombstoning.
        prop_assert_eq!(
            index.tombstone(&obj, tombstone_tick),
            Err(GcError::StillReferenced(obj))
        );

        // Remove the reference and tombstone.
        prop_assert!(index.remove_reference(&obj, &reff), "assertion failed");
        prop_assert!(!index.is_referenced(&obj), "assertion failed");
        let f_tomb = index.tombstone(&obj, tombstone_tick).unwrap();
        prop_assert!(f_tomb.deletion_generation > f0.deletion_generation, "assertion failed");

        // Before retention_ticks elapse, object must be kept.
        if retention_ticks > 1 {
            let early_plan = index.plan(&policy, tombstone_tick + retention_ticks - 1);
            let entry = early_plan
                .entries
                .iter()
                .find(|e| e.object == obj)
                .unwrap();
            prop_assert!(matches!(entry.action, PlanAction::Keep(_)), "assertion failed");
        }

        // At or after tombstone_tick + retention_ticks, object becomes collectable.
        let mature_tick = tombstone_tick
            .saturating_add(retention_ticks)
            .saturating_add(extra_ticks);
        let plan = index.plan(&policy, mature_tick);
        prop_assert!(plan.collectable().contains(&obj), "assertion failed");

        // Mutating the index after planning invalidates the plan's fence.
        let other = [obj_byte.wrapping_add(1); 32];
        index.add_reference(other, reff, 1, mature_tick);
        prop_assert!(matches!(index.execute(&plan), Err(GcError::StaleFence { .. })), "assertion failed");

        // Re-planning with the fresh fence succeeds and collects `obj` while
        // keeping `other` referenced.
        let fresh_plan = index.plan(&policy, mature_tick);
        let collected = index.execute(&fresh_plan).unwrap();
        prop_assert!(collected.contains(&obj), "assertion failed");
        prop_assert!(!collected.contains(&other), "assertion failed");
        prop_assert!(index.is_referenced(&other), "assertion failed");
    }

    /// `PartitionGcBarrier` must retain a blob whenever an explicit pin or live
    /// reference is present, and reject invalid empty `PeerReplicaId`.
    #[test]
    fn prop_partition_gc_barrier_pins_and_peer_id_bounds(
        blob_bytes in any::<[u8; 32]>(),
        grace_ms in 10u64..=10_000u64,
        peer_name in "[a-z0-9_-]{1,24}",
        tomb_ms in 100u64..=50_000u64,
    ) {
        let peer = PeerReplicaId::new(peer_name.clone()).unwrap();
        prop_assert_eq!(peer.as_str(), peer_name.as_str());
        prop_assert!(PeerReplicaId::new("").is_err(), "assertion failed");

        let blob = BlobObjectId::from_bytes(blob_bytes);
        prop_assert_eq!(blob.as_bytes(), &blob_bytes);
        prop_assert_eq!(blob.to_hex().len(), 64);

        let mut barrier = PartitionGcBarrier::solo(grace_ms);
        prop_assert_eq!(barrier.tombstone_grace_ms(), grace_ms);

        barrier.add_explicit_pin(blob, "pin-p10").unwrap();
        let pins = barrier.evaluate_pins_for_blob(blob, &[], tomb_ms.saturating_add(grace_ms));
        prop_assert!(!pins.is_empty(), "assertion failed");

        prop_assert!(barrier.remove_explicit_pin(blob, "pin-p10"), "assertion failed");
        barrier.tombstone_blob(blob, tomb_ms, 0).unwrap();
        prop_assert!(barrier.tombstone_of(&blob).is_some(), "assertion failed");

        // Inside grace window, tombstone grace pin still holds.
        let in_grace = barrier.evaluate_pins_for_blob(blob, &[], tomb_ms);
        prop_assert!(!in_grace.is_empty(), "assertion failed");
    }
}
