//! Cross-module property-based integration tests for `blob_object_store`,
//! `blob_migration`, and `graph_gc`.
//!
//! Validates:
//! - [`ReferenceIndex`] reference counting, `StillReferenced` tombstone rejection,
//!   retention pin protection (`KeepReason::RetainedByPolicy`), generation/age
//!   eligibility, and stale-fence rejection when a racing reference arrives
//!   between [`ReferenceIndex::plan`] and [`ReferenceIndex::execute`].
//! - [`BlobObjectId`] envelope round-trips and [`PeerReplicaId`] length boundary
//!   enforcement (`1..=MAX_PEER_REPLICA_ID_BYTES`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::graph_gc::{
    BlobObjectId, GcError, KeepReason, MAX_PEER_REPLICA_ID_BYTES, PeerReplicaId, PlanAction,
    ReferenceIndex, RetentionPolicy,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ReferenceIndex` must refuse tombstoning referenced objects, respect
    /// retention pins and tombstone age, and reject stale plans when a racing
    /// reference invalidates the fence.
    #[test]
    fn prop_reference_index_tombstone_retention_and_fence_safety(
        obj in any::<[u8; 32]>(),
        ref_a in any::<[u8; 32]>(),
        ref_b in any::<[u8; 32]>(),
        tomb_tick in 10u64..=500u64,
        min_age in 1u64..=100u64,
        pin_extra in 0u64..=50u64,
    ) {
        prop_assume!(ref_a != ref_b);
        let mut idx = ReferenceIndex::new();
        idx.add_reference(obj, ref_a, 1024, 1);
        prop_assert!(idx.is_referenced(&obj), "assertion failed");

        // Tombstoning a live referenced object must fail with StillReferenced.
        prop_assert_eq!(idx.tombstone(&obj, tomb_tick), Err(GcError::StillReferenced(obj)));

        // Pin retention until tomb_tick + pin_extra.
        let pin_until = tomb_tick.saturating_add(pin_extra);
        prop_assert!(idx.retain_until(&obj, pin_until), "assertion failed");

        // Remove the last reference and tombstone.
        prop_assert!(idx.remove_reference(&obj, &ref_a), "assertion failed");
        prop_assert!(!idx.is_referenced(&obj), "assertion failed");
        let _fence = idx.tombstone(&obj, tomb_tick).unwrap();

        let policy = RetentionPolicy::new(0, min_age);
        if pin_extra > 0 {
            let plan_pinned = idx.plan(&policy, tomb_tick);
            prop_assert!(plan_pinned.collectable().is_empty(), "assertion failed");
            prop_assert!(plan_pinned
                .entries
                .iter()
                .any(|e| e.object == obj && e.action == PlanAction::Keep(KeepReason::RetainedByPolicy)), "assertion failed");
        }

        let ready_tick = tomb_tick.saturating_add(min_age).max(pin_until);
        let plan_ready = idx.plan(&policy, ready_tick);
        prop_assert_eq!(plan_ready.collectable(), vec![obj]);

        // A racing reference added after planning must invalidate the fence.
        idx.add_reference(obj, ref_b, 1024, ready_tick);
        prop_assert!(idx.execute(&plan_ready).is_err(), "assertion failed");
        prop_assert!(idx.contains(&obj), "assertion failed");
        prop_assert!(idx.is_referenced(&obj), "assertion failed");
    }

    /// `BlobObjectId` must round-trip cleanly through `EnvelopeId`, and
    /// `PeerReplicaId::new` must enforce the `1..=MAX_PEER_REPLICA_ID_BYTES` bound.
    #[test]
    fn prop_blob_object_id_and_peer_replica_id_boundaries(
        bytes in any::<[u8; 32]>(),
        extra in 1usize..=16usize,
    ) {
        let bid = BlobObjectId::from_bytes(bytes);
        let env_id = bid.to_envelope_id();
        let roundtripped = BlobObjectId::from_envelope_id(env_id).unwrap();
        prop_assert_eq!(roundtripped, bid);
        prop_assert_eq!(roundtripped.as_bytes(), &bytes);

        prop_assert!(PeerReplicaId::new("").is_err(), "assertion failed");
        let ok_id = "r".repeat(MAX_PEER_REPLICA_ID_BYTES);
        let peer = PeerReplicaId::new(ok_id.clone()).unwrap();
        prop_assert_eq!(peer.as_str(), ok_id);
        let too_long = "r".repeat(MAX_PEER_REPLICA_ID_BYTES + extra);
        prop_assert!(PeerReplicaId::new(too_long).is_err(), "assertion failed");
    }
}
