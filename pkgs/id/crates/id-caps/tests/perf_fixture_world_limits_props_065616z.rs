//! Property-based tests for `platform_performance_fixture` (#3) and `world_limits` (#4) — run 065616z.
//!
//! Covers deterministic ECS workload fixture validation, digest stability,
//! overflow refusal, checksum determinism, and `WorldMemoryBudget` accounting
//! invariants (`charged_bytes <= limit_bytes`, basis-point scaling, saturating
//! release, and journal entry charge monotonicity).

use id_caps::platform_performance_fixture::{EcsWorkloadFixture, PerformanceFixtureError};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldExecutionProfile, WorldMemoryBudget,
    WorldMemoryBudgetRefusal, journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn ecs_fixture_validation_digest_and_deterministic_batch(
        entities in 1u64..=64,
        updates in 1u64..=32,
    ) {
        let Ok(fix) = EcsWorkloadFixture::new(entities, updates) else {
            return Err(TestCaseError::fail("small non-zero counts should succeed"));
        };
        prop_assert_eq!(fix.entity_count(), entities);
        prop_assert_eq!(fix.updates_per_batch(), updates);
        prop_assert_eq!(fix.update_operations_per_batch(), entities * updates);

        // Digest is 64 lowercase hex chars and deterministic.
        let d1 = fix.digest();
        let d2 = fix.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.chars().all(|c| c.is_ascii_hexdigit()));

        // Batch execution is deterministic across repeated runs.
        let Ok(c1) = fix.run_batch() else {
            return Err(TestCaseError::fail("small fixture run_batch should succeed"));
        };
        let Ok(c2) = fix.run_batch() else {
            return Err(TestCaseError::fail("second run_batch should succeed"));
        };
        prop_assert_eq!(c1, c2);

        // Distinct parameters yield distinct digests.
        let Ok(other) = EcsWorkloadFixture::new(entities + 1, updates) else {
            return Err(TestCaseError::fail("entities + 1 should succeed"));
        };
        prop_assert_ne!(d1, other.digest());
    }

    #[test]
    fn ecs_fixture_rejects_zero_and_overflow(
        n in 1u64..=1000,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, n),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(n, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, n),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(n, u64::MAX),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
    }

    #[test]
    fn world_memory_budget_charge_release_invariants(
        limit in 1u64..=100_000,
        ops in proptest::collection::vec((any::<bool>(), 0u64..=60_000), 1..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_charged = 0u64;
        let mut expected_hwm = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, bytes) in ops {
            if is_charge {
                let res = budget.try_charge(bytes);
                match expected_charged.checked_add(bytes) {
                    Some(total) if total <= limit => {
                        prop_assert_eq!(res, Ok(()));
                        expected_charged = total;
                        expected_hwm = expected_hwm.max(total);
                    }
                    _ => {
                        expected_refusals += 1;
                        prop_assert_eq!(
                            res,
                            Err(WorldMemoryBudgetRefusal {
                                limit_bytes: limit,
                                charged_bytes: expected_charged,
                                requested_bytes: bytes,
                            })
                        );
                        if let Err(refusal) = res {
                            prop_assert_eq!(
                                refusal.deficit_bytes(),
                                expected_charged
                                    .saturating_add(bytes)
                                    .saturating_sub(limit)
                            );
                        }
                    }
                }
            } else {
                budget.release(bytes);
                expected_charged = expected_charged.saturating_sub(bytes);
            }

            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hwm);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
            prop_assert_eq!(budget.is_at_limit(), expected_charged >= limit);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() >= budget.utilization_bps());
        }

        // Overflowing charge at u64::MAX is refused cleanly.
        let overflow = budget.try_charge(u64::MAX);
        prop_assert!(overflow.is_err());
        prop_assert_eq!(budget.charged_bytes(), expected_charged);
    }

    #[test]
    fn journal_entry_charge_monotonic_and_profile_default_valid(
        a in 0usize..=1_000_000,
        b in 0usize..=1_000_000,
    ) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(b);
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        if a <= b {
            prop_assert!(ca <= cb);
        } else {
            prop_assert!(ca >= cb);
        }
        prop_assert!(WorldExecutionProfile::default().validate().is_ok());
    }
}
