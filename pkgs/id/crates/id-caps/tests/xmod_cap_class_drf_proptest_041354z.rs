//! Property-based tests for `cap_class` resolution invariants
//! and `quota_cap::drf::DrfScheduler` pool-conservation invariants.
//!
//! Covers:
//! - `cap_class`, `resolve_cap_class`, and `is_known_cap_class` consistency on arbitrary strings.
//! - Unknown class fallback invariants (`is_unknown() == true`, `disclosing() == true`).
//! - `DrfScheduler::new` positive-capacity construction, conservation invariant, zero initial
//!   allocation, empty schedule rounds, and unknown-tenant error handling.

use id_caps::cap_class::{cap_class, is_known_cap_class, resolve_cap_class};
use id_caps::quota_cap::{DrfScheduler, ResourceVector};
use proptest::prelude::*;

fn arb_positive_pool() -> impl Strategy<Value = ResourceVector> {
    (
        1_u64..=10_000_000_u64,
        1_u64..=10_000_000_u64,
        1_u64..=10_000_000_u64,
        1_u64..=10_000_000_u64,
        1_u64..=10_000_000_u64,
        1_u64..=1_000_u64,
    )
        .prop_map(
            |(
                compute_fuel,
                memory_bytes,
                storage_bytes,
                ingress_bandwidth_bps,
                egress_bandwidth_bps,
                concurrent_slots,
            )| ResourceVector {
                compute_fuel,
                memory_bytes,
                storage_bytes,
                ingress_bandwidth_bps,
                egress_bandwidth_bps,
                concurrent_slots,
            },
        )
}

proptest! {
    #[test]
    fn cap_class_lookup_and_resolve_agree_on_known_and_unknown_ids(raw in ".*") {
        let known = is_known_cap_class(&raw);
        let looked = cap_class(&raw);
        prop_assert_eq!(looked.is_some(), known);

        let resolved = resolve_cap_class(&raw);
        if let Some(c) = looked {
            prop_assert_eq!(resolved, c);
            prop_assert_eq!(resolved.disclosing(), resolved.message.is_some());
        } else {
            prop_assert!(resolved.is_unknown());
            prop_assert!(resolved.disclosing());
        }
    }

    #[test]
    fn drf_scheduler_empty_pool_preserves_conservation_and_rejects_unknown_tenants(
        pool in arb_positive_pool(),
        tenant in "[a-z][a-z0-9_-]{2,14}",
        now in any::<u64>(),
    ) {
        let mut sched = match DrfScheduler::new(pool) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("DrfScheduler::new failed: {e:?}"))),
        };
        prop_assert_eq!(sched.pool_capacity(), pool);
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert!(sched.tenant_ids().is_empty());
        prop_assert_eq!(sched.tenant_allocated(&tenant), None);
        prop_assert_eq!(sched.tenant_tasks_allocated(&tenant), None);
        prop_assert_eq!(sched.tenant_limits(&tenant), None);
        prop_assert!(sched.is_tenant_active(&tenant, now).is_err());
        prop_assert!(sched.schedule_next(now).is_none());
        prop_assert!(sched.schedule_round(now, 8).is_empty());
        prop_assert!(sched.reclaim_expired(now).is_empty());
        prop_assert!(sched.conservation_invariant_holds());
    }
}
