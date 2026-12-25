//! Cross-module property-based tests for `quota_cap::drf`, `account_quota`,
//! and `population_budget` (`20261224-105607z`).
//!
//! Verifies:
//! - `DrfScheduler::new` rejects any resource pool with a zero dimension and
//!   accepts strictly positive 6-axis `ResourceVector` pools.
//! - `AccountQuotas::validate` rejects zero on any axis and `FuelRateBudget`
//!   enforces per-window ceilings while resetting after `FUEL_RATE_WINDOW`.
//! - `StandingPopulation` enforces `PopulationPolicy` caps, idempotent
//!   re-admission of existing members, and clean release back to zero.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::population_budget::{PopulationPolicy, StandingPopulation};
use id_caps::quota_cap::{DrfScheduler, ResourceVector};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_drf_scheduler_pool_positivity_boundary(
        zero_dim in 0usize..6usize,
        cap_val in 1u64..=100_000u64,
    ) {
        let valid_pool = ResourceVector::from_array([cap_val; 6]);
        prop_assert!(DrfScheduler::new(valid_pool).is_ok());

        let mut invalid = [cap_val; 6];
        invalid[zero_dim] = 0;
        let zero_pool = ResourceVector::from_array(invalid);
        prop_assert!(DrfScheduler::new(zero_pool).is_err());
    }

    #[test]
    fn prop_account_quotas_validation_and_fuel_rate_window_reset(
        max_worlds in 1u32..=500u32,
        max_storage in 1u64..=1_000_000_000u64,
        limit in 10u64..=10_000u64,
        first_frac in 1u64..=99u64,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let bad_worlds = AccountQuotas { max_worlds: 0, ..quotas };
        prop_assert!(bad_worlds.validate().is_err());
        let bad_storage = AccountQuotas { max_storage_bytes: 0, ..quotas };
        prop_assert!(bad_storage.validate().is_err());
        let bad_fuel = AccountQuotas { max_fuel_per_second: 0, ..quotas };
        prop_assert!(bad_fuel.validate().is_err());

        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let first = (limit.saturating_mul(first_frac) / 100).max(1);
        let rest = limit.saturating_sub(first);
        prop_assert!(budget.try_charge(t0, first).is_ok());
        prop_assert!(budget.try_charge(t0, rest).is_ok());
        prop_assert_eq!(budget.charged_in_window(), limit);
        prop_assert_eq!(budget.total_charged(), limit);

        prop_assert!(budget.try_charge(t0, 1).is_err());
        prop_assert_eq!(budget.refusal_count(), 1);

        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(5);
        prop_assert!(budget.try_charge(t1, first).is_ok());
        prop_assert_eq!(budget.charged_in_window(), first);
        prop_assert_eq!(budget.total_charged(), limit.saturating_add(first));
    }

    #[test]
    fn prop_standing_population_admit_idempotent_cap_and_release(
        cap in 0u32..=12u32,
        attempts in 1usize..=16usize,
    ) {
        let mut caps = BTreeMap::new();
        caps.insert("player".to_owned(), cap);
        let policy = PopulationPolicy {
            population_caps: caps,
            event_budgets: BTreeMap::new(),
        };
        prop_assert_eq!(policy.cap("player"), Some(cap));

        let mut pop = StandingPopulation::new();
        let mut admitted = Vec::new();
        let cap_usize = usize::try_from(cap).unwrap_or(0);
        for idx in 0..attempts {
            let member = format!("member-{idx}");
            let res = pop.admit(&policy, "player", &member);
            if idx < cap_usize {
                prop_assert!(res.is_ok());
                prop_assert!(pop.admit(&policy, "player", &member).is_ok());
                admitted.push(member);
            } else {
                prop_assert!(res.is_err());
            }
        }
        prop_assert_eq!(pop.count("player"), admitted.len());
        prop_assert!(pop.over_cap(&policy).is_empty());

        for member in &admitted {
            prop_assert!(pop.release("player", member));
        }
        prop_assert_eq!(pop.count("player"), 0);
    }
}
