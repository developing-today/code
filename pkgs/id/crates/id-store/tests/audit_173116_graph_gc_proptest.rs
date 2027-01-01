//! Property-based audit tests for `id_store::graph_gc` (run 173116).
//!
//! Refs #10253, #9084, #9130, #9137.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::graph_gc::{
    BlobGcBarrierError, BlobObjectId, GcError, KeepReason, MAX_PEER_REPLICA_ID_BYTES,
    PHYSICAL_DELETION_ENABLED, PeerReplicaId, PlanAction, ReferenceIndex, RetentionPolicy,
};
use proptest::prelude::*;

proptest! {
    /// Fenced two-phase GC lifecycle: referenced -> unreferenced -> tombstoned ->
    /// collectable once generation distance and tombstone age thresholds are met,
    /// while any mutation invalidates older fences (`StaleFence`) and current fences
    /// refuse physical deletion (`PhysicalDeletionDisabled`) without mutating state.
    #[test]
    fn reference_index_two_phase_tombstone_and_fence_cas_invariants(
        obj in any::<[u8; 32]>(),
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        size_bytes in 1u64..=1_000_000u64,
        mark_tick in 0u64..=10_000u64,
        min_gens in 0u64..=4u64,
        min_age in 0u64..=500u64,
    ) {
        prop_assume!(r1 != r2);
        prop_assert!(!PHYSICAL_DELETION_ENABLED);

        let mut idx = ReferenceIndex::new();
        prop_assert!(idx.is_empty());
        prop_assert_eq!(idx.object_count(), 0);
        prop_assert_eq!(idx.total_bytes(), 0);

        // Unknown object cannot be tombstoned or retained.
        prop_assert_eq!(idx.tombstone(&obj, mark_tick), Err(GcError::UnknownObject(obj)));
        prop_assert!(!idx.retain_until(&obj, mark_tick + 10));

        // Add two references: object is live and cannot be tombstoned.
        let g1 = idx.add_reference(obj, r1, size_bytes, mark_tick);
        let g2 = idx.add_reference(obj, r2, size_bytes.saturating_add(99), mark_tick);
        prop_assert!(g2 > g1);
        prop_assert!(idx.contains(&obj));
        prop_assert!(idx.is_referenced(&obj));
        prop_assert_eq!(idx.total_bytes(), size_bytes);
        prop_assert_eq!(idx.tombstone(&obj, mark_tick), Err(GcError::StillReferenced(obj)));

        // Remove both references -> eligible for tombstone.
        prop_assert!(idx.remove_reference(&obj, &r1));
        prop_assert!(idx.is_referenced(&obj));
        prop_assert!(idx.remove_reference(&obj, &r2));
        prop_assert!(!idx.is_referenced(&obj));
        prop_assert!(!idx.remove_reference(&obj, &r2));

        let policy = RetentionPolicy::new(min_gens, min_age);
        // Before tombstone, plan keeps as TombstonePending.
        let pre_plan = idx.plan(&policy, mark_tick.saturating_add(min_age));
        prop_assert_eq!(pre_plan.collectable_count(), 0);
        prop_assert_eq!(pre_plan.kept_count(), 1);
        prop_assert_eq!(
            pre_plan.entries[0].action,
            PlanAction::Keep(KeepReason::TombstonePending)
        );

        // Tombstone advances both deletion_generation and index_generation, invalidating pre_plan.
        let fence_after_tomb = idx.tombstone(&obj, mark_tick).unwrap();
        prop_assert_eq!(idx.tombstoned_count(), 1);
        prop_assert!(matches!(
            idx.execute(&pre_plan),
            Err(GcError::StaleFence { presented, current })
                if presented == pre_plan.fence && current == fence_after_tomb
        ), "expected Err");

        // Advance index_generation by `min_gens` via an unrelated object.
        let mut other = obj;
        other[0] = other[0].wrapping_add(1);
        for step in 0..min_gens {
            let mut ref_id = r1;
            ref_id[0] = ref_id[0].wrapping_add(step as u8);
            let _ = idx.add_reference(other, ref_id, 1, mark_tick);
        }

        // At mark_tick + min_age, `obj` is collectable unless retained.
        let collect_tick = mark_tick.saturating_add(min_age);
        let ready_plan = idx.plan(&policy, collect_tick);
        let obj_entry = ready_plan.entries.iter().find(|e| e.object == obj).unwrap();
        prop_assert_eq!(obj_entry.action, PlanAction::Collect);

        // Executing a current plan fails closed with PhysicalDeletionDisabled and preserves objects.
        prop_assert_eq!(idx.execute(&ready_plan), Err(GcError::PhysicalDeletionDisabled));
        prop_assert!(idx.contains(&obj));

        // A retention pin strictly above collect_tick overrides Collect with RetainedByPolicy.
        let pin_tick = collect_tick.saturating_add(1);
        prop_assert!(idx.retain_until(&obj, pin_tick));
        let pinned_plan = idx.plan(&policy, collect_tick);
        let pinned_entry = pinned_plan.entries.iter().find(|e| e.object == obj).unwrap();
        prop_assert_eq!(pinned_entry.action, PlanAction::Keep(KeepReason::RetainedByPolicy));

        // Re-adding a reference clears the tombstone completely.
        let _ = idx.add_reference(obj, r1, size_bytes, collect_tick);
        prop_assert_eq!(idx.tombstoned_count(), 0);
        prop_assert!(idx.is_referenced(&obj));
    }

    /// `BlobObjectId` round-trips through `EnvelopeId` (`RawBlake3_256`) and 64-char hex.
    #[test]
    fn blob_object_id_roundtrip_and_hex_length(bytes in any::<[u8; 32]>()) {
        let bid = BlobObjectId::from_bytes(bytes);
        prop_assert_eq!(bid.as_bytes(), &bytes);
        prop_assert_eq!(bid.to_hex().len(), 64);
        prop_assert_eq!(bid.to_string(), bid.to_hex());

        let env = bid.to_envelope_id();
        prop_assert_eq!(BlobObjectId::from_envelope_id(env), Ok(bid));

        // Non-RawBlake3_256 profile (AtlasChunkSha256Utf8) fails closed.
        let wrong_env = EnvelopeId::from_content_id(ContentId::new(HashProfile::AtlasChunkSha256Utf8, bytes));
        prop_assert_eq!(
            BlobObjectId::from_envelope_id(wrong_env),
            Err(BlobGcBarrierError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8))
        );
    }

    /// `PeerReplicaId::new` accepts valid `1..=128` byte printable IDs and rejects
    /// blank, oversized, or control-character strings.
    #[test]
    fn peer_replica_id_validation_boundaries(
        valid in "[a-zA-Z0-9._-]{1,128}",
        extra in 1usize..=32usize,
    ) {
        let peer = PeerReplicaId::new(valid.clone()).unwrap();
        prop_assert_eq!(peer.as_str(), valid.as_str());
        prop_assert_eq!(peer.to_string(), valid);

        prop_assert_eq!(PeerReplicaId::new(""), Err(BlobGcBarrierError::InvalidPeerId));
        prop_assert_eq!(PeerReplicaId::new("   "), Err(BlobGcBarrierError::InvalidPeerId));
        prop_assert_eq!(PeerReplicaId::new("peer\x00id"), Err(BlobGcBarrierError::InvalidPeerId));
        prop_assert_eq!(PeerReplicaId::new("peer\x7fid"), Err(BlobGcBarrierError::InvalidPeerId));
        let too_long = "p".repeat(MAX_PEER_REPLICA_ID_BYTES + extra);
        prop_assert_eq!(PeerReplicaId::new(too_long), Err(BlobGcBarrierError::InvalidPeerId));
    }
}
