//! Pass-4 property-based audit tests for `id_store::graph_gc` (Refs #10253, Refs #9130, Refs #9137).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::graph_gc::{
    GcError, KeepReason, PHYSICAL_DELETION_ENABLED, PlanAction, ReferenceIndex, RetentionPolicy,
};
use proptest::prelude::*;

fn obj(seed: u8) -> [u8; 32] {
    [seed; 32]
}

fn rref(seed: u8) -> [u8; 32] {
    [seed.wrapping_add(128); 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// ReferenceIndex invariants: `total_bytes()` saturates cleanly, tombstoning a referenced
    /// object fails with `StillReferenced`, and re-adding a reference clears any tombstone.
    #[test]
    fn reference_lifecycle_and_tombstone_clearing(
        obj_seed in 1u8..100u8,
        ref_a in 1u8..50u8,
        ref_b in 51u8..100u8,
        size in any::<u64>(),
        mark_tick in 0u64..10_000u64,
    ) {
        let mut idx = ReferenceIndex::new();
        prop_assert!(idx.is_empty());
        prop_assert!(!PHYSICAL_DELETION_ENABLED);

        let o = obj(obj_seed);
        let ra = rref(ref_a);
        let rb = rref(ref_b);

        // Unknown object cannot be tombstoned.
        prop_assert_eq!(idx.tombstone(&o, mark_tick), Err(GcError::UnknownObject(o)));

        let g1 = idx.add_reference(o, ra, size, mark_tick);
        prop_assert_eq!(idx.fence().index_generation, g1);
        prop_assert_eq!(idx.object_count(), 1);
        prop_assert_eq!(idx.total_bytes(), size);
        prop_assert!(idx.is_referenced(&o));

        // Still referenced -> tombstone fails.
        prop_assert_eq!(idx.tombstone(&o, mark_tick), Err(GcError::StillReferenced(o)));

        // Remove last reference -> now tombstonable.
        prop_assert!(idx.remove_reference(&o, &ra));
        prop_assert!(!idx.remove_reference(&o, &ra));
        prop_assert!(!idx.is_referenced(&o));

        let f_tomb = idx.tombstone(&o, mark_tick).unwrap();
        prop_assert_eq!(f_tomb.deletion_generation, 1);
        prop_assert_eq!(idx.tombstoned_count(), 1);

        // Re-adding a reference clears the tombstone and advances index_generation.
        let g_live = idx.add_reference(o, rb, size, mark_tick + 1);
        prop_assert!(g_live > f_tomb.index_generation);
        prop_assert_eq!(idx.tombstoned_count(), 0);
        prop_assert!(idx.is_referenced(&o));
    }

    /// Two-phase retention policy & fence CAS: an unreferenced tombstoned object is only
    /// `PlanAction::Collect` once retention expires, `min_generations_past_tombstone` is met,
    /// and `min_tombstone_age_ticks` is met; any mutation invalidates the plan fence.
    #[test]
    fn plan_policy_thresholds_and_fence_cas(
        min_gens in 0u64..4u64,
        min_age in 0u64..500u64,
        mark_tick in 10u64..500u64,
        retain_extra in 0u64..200u64,
        eval_delta in 0u64..800u64,
    ) {
        let mut idx = ReferenceIndex::new();
        let target = obj(1);
        let bystander = obj(2);

        idx.add_reference(target, rref(1), 64, 0);
        idx.remove_reference(&target, &rref(1));

        let until_tick = mark_tick.saturating_add(retain_extra);
        prop_assert!(idx.retain_until(&target, until_tick));
        let tomb_fence = idx.tombstone(&target, mark_tick).unwrap();

        // Advance index_generation by `min_gens` using an unrelated bystander object.
        for step in 0..min_gens {
            idx.add_reference(bystander, rref((step as u8) + 10), 16, mark_tick);
        }

        let policy = RetentionPolicy::new(min_gens, min_age);
        let now_tick = mark_tick.saturating_add(eval_delta);
        let plan = idx.plan(&policy, now_tick);

        prop_assert_eq!(plan.fence, idx.fence());
        prop_assert_eq!(plan.collectable_count() + plan.kept_count(), plan.entries.len());

        let row = plan.entries.iter().find(|e| e.object == target).unwrap();
        let gens_past = idx.fence().index_generation.saturating_sub(tomb_fence.index_generation);
        let expected_action = if until_tick > now_tick {
            PlanAction::Keep(KeepReason::RetainedByPolicy)
        } else if gens_past >= min_gens && eval_delta >= min_age {
            PlanAction::Collect
        } else {
            PlanAction::Keep(KeepReason::TombstonePending)
        };
        prop_assert_eq!(row.action, expected_action);

        // Fresh fence -> PhysicalDeletionDisabled.
        prop_assert_eq!(idx.execute(&plan), Err(GcError::PhysicalDeletionDisabled));

        // Mutating the index invalidates the plan fence -> StaleFence.
        idx.add_reference(bystander, rref(99), 16, now_tick);
        prop_assert!(matches!(
            idx.execute(&plan),
            Err(GcError::StaleFence { presented, current })
                if presented == plan.fence && current == idx.fence()
        ), "assertion failed");
    }
}
