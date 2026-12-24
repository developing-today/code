//! Cross-module property-based integration tests covering `graph_gc`,
//! `instance_persistence::lifecycle_gc`, and `use_count_bounds`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;

use id_store::graph_gc::{
    GcError, KeepReason, PHYSICAL_DELETION_ENABLED, PlanAction, ReferenceIndex, RetentionPolicy,
};
use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};

fn obj_id(tag: u8, n: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = tag;
    out[1..9].copy_from_slice(&n.to_le_bytes());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn graph_gc_fenced_planner_tombstone_resurrection_and_stale_fence_invariants(
        obj_seq in 1u64..10_000,
        size_bytes in 1u64..1_000_000,
        min_gens in 0u64..4,
        min_age in 1u64..500,
        t0 in 1_000u64..10_000,
    ) {
        prop_assert!(!PHYSICAL_DELETION_ENABLED, "assertion failed");

        let mut index = ReferenceIndex::new();
        let target = obj_id(1, obj_seq);
        let other = obj_id(2, obj_seq);
        let ref_a = obj_id(10, obj_seq);
        let ref_b = obj_id(11, obj_seq);

        let gen1 = index.add_reference(target, ref_a, size_bytes, t0);
        prop_assert_eq!(gen1, 1);
        prop_assert!(index.contains(&target), "assertion failed");
        prop_assert!(index.is_referenced(&target), "assertion failed");
        prop_assert_eq!(index.tombstone(&target, t0), Err(GcError::StillReferenced(target)));

        // Unknown object cannot be tombstoned.
        prop_assert_eq!(index.tombstone(&other, t0), Err(GcError::UnknownObject(other)));

        // Remove last reference and tombstone.
        prop_assert!(index.remove_reference(&target, &ref_a), "assertion failed");
        prop_assert!(!index.is_referenced(&target), "assertion failed");
        let fence_after_tombstone = index.tombstone(&target, t0).unwrap();
        prop_assert_eq!(fence_after_tombstone, index.fence());

        // Advance index generations on an unrelated object so `min_gens` is satisfied.
        for step in 0..min_gens {
            let _ = index.add_reference(other, obj_id(20, step), 64, t0 + 1);
        }

        let policy = RetentionPolicy::new(min_gens, min_age);

        // Before `min_age` elapses, target stays TombstonePending.
        let early_plan = index.plan(&policy, t0 + min_age - 1);
        prop_assert!(early_plan.collectable().is_empty(), "assertion failed");
        let early_entry = early_plan
            .entries
            .iter()
            .find(|e| e.object == target)
            .unwrap();
        prop_assert_eq!(
            early_entry.action,
            PlanAction::Keep(KeepReason::TombstonePending)
        );

        // Once both generation distance and age are met, target is listed as Collect,
        // while execution refuses with PhysicalDeletionDisabled on a current fence.
        let ready_plan = index.plan(&policy, t0 + min_age);
        prop_assert_eq!(ready_plan.collectable(), vec![target]);
        prop_assert_eq!(index.execute(&ready_plan), Err(GcError::PhysicalDeletionDisabled));

        // A retention pin overrides collection until the pin expires.
        prop_assert!(index.retain_until(&target, t0 + min_age + 10), "assertion failed");
        let pinned_plan = index.plan(&policy, t0 + min_age);
        prop_assert!(pinned_plan.collectable().is_empty(), "assertion failed");
        let pinned_entry = pinned_plan
            .entries
            .iter()
            .find(|e| e.object == target)
            .unwrap();
        prop_assert_eq!(
            pinned_entry.action,
            PlanAction::Keep(KeepReason::RetainedByPolicy)
        );

        // A racing fresh reference clears the tombstone and invalidates the old plan's fence.
        let _ = index.add_reference(target, ref_b, size_bytes, t0 + min_age + 1);
        prop_assert!(index.is_referenced(&target), "assertion failed");
        prop_assert!(matches!(
            index.execute(&ready_plan),
            Err(GcError::StaleFence { .. })
        ), "assertion failed");
    }

    #[test]
    fn use_count_bounds_enforcer_budget_isolation_and_saturation_invariants(
        grant_id in "[a-z0-9_-]{3,16}",
        cap in "[a-z0-9._-]{3,16}",
        holder in "[a-z0-9_-]{3,16}",
        limit_a in 0u64..16,
        limit_b in 0u64..16,
        extra_attempts in 1u64..8,
    ) {
        let grant = CapabilityGrant::new(grant_id.clone(), cap.clone(), holder.clone());

        // Protocol grant serializes cleanly without carrying use counters.
        let json = serde_json::to_string(&grant).unwrap();
        let rt: CapabilityGrant = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&rt, &grant);

        // Two hosts enforcing the same grant hold completely independent local budgets.
        let mut host_a = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit_a));
        let mut host_b = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit_b));

        for step in 0..limit_a {
            prop_assert!(host_a.would_admit(), "assertion failed");
            prop_assert_eq!(
                host_a.record_use(),
                UseDecision::Admitted {
                    used: step + 1,
                    remaining: Some(limit_a - (step + 1)),
                }
            );
        }
        prop_assert!(!host_a.would_admit(), "assertion failed");
        // Denied attempts never consume budget or advance `used`.
        for _ in 0..extra_attempts {
            prop_assert_eq!(
                host_a.record_use(),
                UseDecision::DeniedLocalLimit { limit: limit_a }
            );
            prop_assert_eq!(host_a.used, limit_a);
        }

        // Host B is unaffected by Host A's exhaustion.
        prop_assert_eq!(host_b.used, 0);
        prop_assert_eq!(host_b.would_admit(), limit_b > 0);
        if limit_b > 0 {
            prop_assert_eq!(
                host_b.record_use(),
                UseDecision::Admitted {
                    used: 1,
                    remaining: Some(limit_b - 1),
                }
            );
        }

        // Unlimited policy saturates cleanly at u64::MAX without wrapping or panicking.
        let mut unlimited = HostUseEnforcer::new(&grant, LocalUsePolicy::unlimited());
        unlimited.used = u64::MAX;
        prop_assert!(unlimited.would_admit(), "assertion failed");
        prop_assert_eq!(
            unlimited.record_use(),
            UseDecision::Admitted {
                used: u64::MAX,
                remaining: None,
            }
        );
    }
}
