//! Property-based tests for `platform_performance_fixture` and
//! `population_budget` invariants.
//!
//! Covers:
//! - `platform_performance_fixture::EcsWorkloadFixture` validation (`ZeroWork`,
//!   `WorkCountOverflow`), operation-count accounting, digest determinism, and
//!   repeatable batch checksums.
//! - `population_budget::PopulationPolicy` validation, `StandingPopulation`
//!   cap enforcement / idempotency / release / `over_cap`, and `EventMeter`
//!   windowed budget charging, exhaustion, and expiry pruning.

use id_caps::platform_performance_fixture::{EcsWorkloadFixture, PerformanceFixtureError};
use id_caps::population_budget::{EventBudget, EventMeter, PopulationPolicy, StandingPopulation};
use id_caps::role_config::RoleRegistry;
use proptest::prelude::*;

const TEST_NOW: u64 = 1_800_000_000;

fn key_strategy() -> impl Strategy<Value = String> {
    "member-[a-z0-9]{2,10}"
}

proptest! {
    #[test]
    fn ecs_workload_fixture_rejects_zero_and_overflow_and_is_deterministic(
        entities in 1u64..=32u64,
        updates in 1u64..=16u64,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, updates),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(entities, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fx = EcsWorkloadFixture::new(entities, updates)
            .map_err(|e| TestCaseError::fail(format!("valid fixture rejected: {e:?}")))?;
        prop_assert_eq!(fx.entity_count(), entities);
        prop_assert_eq!(fx.updates_per_batch(), updates);
        prop_assert_eq!(fx.update_operations_per_batch(), entities * updates);
        prop_assert_eq!(fx.digest(), fx.digest());

        let sum_a = fx
            .run_batch()
            .map_err(|e| TestCaseError::fail(format!("run_batch failed: {e:?}")))?;
        let sum_b = fx
            .run_batch()
            .map_err(|e| TestCaseError::fail(format!("second run_batch failed: {e:?}")))?;
        prop_assert_eq!(sum_a, sum_b);
    }

    #[test]
    fn population_policy_validates_known_roles_and_rejects_unknown(
        cap in 0u32..50u32,
        events in 1u32..100u32,
        window_secs in 1u64..3600u64,
    ) {
        let mut registry = RoleRegistry::new("world");
        registry.install_starters("owner", TEST_NOW);

        let mut policy = PopulationPolicy::default();
        prop_assert!(policy.is_unlimited());

        policy.population_caps.insert("participant".to_owned(), cap);
        policy.event_budgets.insert(
            "participant".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.cap("participant"), Some(cap));
        prop_assert_eq!(
            policy.budget("participant"),
            Some(EventBudget {
                events,
                window_secs,
            })
        );
        prop_assert!(policy.validate(&registry).is_ok());

        let mut bad = policy.clone();
        bad.population_caps
            .insert("unknown-role-xyz".to_owned(), 1);
        prop_assert!(bad.validate(&registry).is_err());
    }

    #[test]
    fn standing_population_enforces_cap_idempotency_and_release(
        cap in 1u32..=6u32,
        keys in proptest::collection::btree_set(key_strategy(), 1..=10),
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("participant".to_owned(), cap);

        let mut pop = StandingPopulation::new();
        let mut admitted = Vec::new();
        for key in keys {
            let res = pop.admit(&policy, "participant", &key);
            if admitted.len() < cap as usize {
                prop_assert!(res.is_ok());
                // Re-admitting an existing member is idempotent even at cap.
                prop_assert!(pop.admit(&policy, "participant", &key).is_ok());
                admitted.push(key);
            } else {
                prop_assert!(res.is_err());
            }
        }
        prop_assert_eq!(pop.count("participant"), admitted.len());
        prop_assert_eq!(pop.total_members(), admitted.len());
        prop_assert_eq!(
            pop.remaining_capacity(&policy, "participant"),
            Some((cap as usize).saturating_sub(admitted.len()))
        );
        prop_assert!(pop.over_cap(&policy).is_empty());

        if let Some(first) = admitted.first() {
            prop_assert!(pop.contains("participant", first));
            prop_assert!(pop.release("participant", first));
            prop_assert!(!pop.contains("participant", first));
            prop_assert!(!pop.release("participant", first));
        }
    }

    #[test]
    fn event_meter_enforces_windowed_budget_and_resets_after_window(
        events in 1u32..=8u32,
        window_secs in 10u64..=300u64,
        start in 1_000_000u64..10_000_000u64,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "participant".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );

        let mut meter = EventMeter::new();
        for i in 0..events {
            let charge = meter.charge(&policy, "participant", start);
            prop_assert!(charge.is_allowed());
            prop_assert_eq!(
                meter.remaining(&policy, "participant", start),
                Some(events - i - 1)
            );
        }

        let over = meter.charge(&policy, "participant", start);
        prop_assert!(over.is_exhausted());
        prop_assert_eq!(meter.exhausted(&policy, start).len(), 1);

        let after_window = start + window_secs;
        let pruned = meter.prune_expired(&policy, after_window);
        prop_assert_eq!(pruned, 1);
        prop_assert!(meter.charge(&policy, "participant", after_window).is_allowed());
    }
}
