//! Property-based tests for `id_caps::account_quota` (Refs #1067, Refs #557).
//!
//! Covers `AccountQuotas` validation boundaries, `FuelRateBudget` conservation
//! and atomic refusal invariants, `would_admit` preflight equivalence, exact
//! `FUEL_RATE_WINDOW` rollover and clock-step-back handling, `u64::MAX`
//! checked-add overflow refusals, and oversized single-charge refusals.

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn account_quotas_validate_iff_all_fields_nonzero(
        max_worlds in prop_oneof![Just(0u32), 1u32..=1000u32],
        max_storage_bytes in prop_oneof![Just(0u64), 1u64..=10_000_000u64],
        max_fuel_per_second in prop_oneof![Just(0u64), 1u64..=10_000_000u64],
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), expected_ok);
        prop_assert_eq!(quotas.fuel_budget().limit_per_second(), max_fuel_per_second);

        let defaults = AccountQuotas::default();
        prop_assert!(defaults.validate().is_ok());
        prop_assert_eq!(defaults.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
        prop_assert_eq!(defaults.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
        prop_assert_eq!(defaults.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
    }

    #[test]
    fn fuel_rate_budget_conservation_preflight_and_atomic_refusals(
        limit in 1u64..=100_000u64,
        ops in prop::collection::vec((0u64..=1_500u64, 0u64..=120_000u64), 1..=25),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();
        let mut expected_total = 0u64;
        let mut expected_refusals = 0u64;

        prop_assert_eq!(budget.remaining_at(now), limit);
        prop_assert_eq!(budget.time_until_rollover(now), Duration::ZERO);

        for (dt_ms, fuel) in ops {
            now += Duration::from_millis(dt_ms);
            let preflight = budget.would_admit(now, fuel);
            let before_total = budget.total_charged();
            let before_refusals = budget.refusal_count();

            match budget.try_charge(now, fuel) {
                Ok(()) => {
                    prop_assert!(preflight);
                    expected_total = expected_total.saturating_add(fuel);
                    prop_assert_eq!(budget.total_charged(), expected_total);
                    prop_assert_eq!(budget.refusal_count(), before_refusals);
                }
                Err(refusal) => {
                    prop_assert!(!preflight);
                    expected_refusals += 1;
                    prop_assert_eq!(budget.total_charged(), before_total);
                    prop_assert_eq!(budget.refusal_count(), expected_refusals);
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(
                        refusal.remaining_in_window(),
                        limit.saturating_sub(refusal.charged_in_window)
                    );
                    prop_assert_eq!(
                        refusal.deficit(),
                        fuel.saturating_sub(refusal.remaining_in_window())
                    );
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                    prop_assert!(!refusal.to_string().is_empty());
                }
            }

            prop_assert!(budget.charged_in_window() <= limit);
            prop_assert_eq!(
                budget.charged_in_window() + budget.remaining_in_window(),
                limit
            );
        }
    }

    #[test]
    fn window_rollover_boundary_and_clock_step_back_never_grant_free_window(
        limit in 10u64..=100_000u64,
        charge_frac in 1u64..=10u64,
        sub_window_ms in 0u64..1_000u64,
        extra_roll_ms in 0u64..2_000u64,
        back_ms in 1u64..5_000u64,
    ) {
        let first_charge = (limit / charge_frac).max(1);
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();

        prop_assert_eq!(budget.try_charge(t0, first_charge), Ok(()));
        let expected_rem = limit - first_charge;

        // Strictly before FUEL_RATE_WINDOW: same window.
        let t_sub = t0 + Duration::from_millis(sub_window_ms);
        prop_assert_eq!(budget.remaining_at(t_sub), expected_rem);
        prop_assert_eq!(
            budget.time_until_rollover(t_sub),
            FUEL_RATE_WINDOW.saturating_sub(Duration::from_millis(sub_window_ms))
        );

        // Clock stepping backwards stays in current window and refuses over-budget charge.
        if let Some(t_back) = t0.checked_sub(Duration::from_millis(back_ms)) {
            prop_assert_eq!(budget.remaining_at(t_back), expected_rem);
            prop_assert_eq!(budget.time_until_rollover(t_back), FUEL_RATE_WINDOW);
            prop_assert!(budget.try_charge(t_back, expected_rem + 1).is_err());
            prop_assert_eq!(budget.charged_in_window(), first_charge);
        }

        // At or past FUEL_RATE_WINDOW: fresh window opens.
        let t_roll = t0 + FUEL_RATE_WINDOW + Duration::from_millis(extra_roll_ms);
        prop_assert_eq!(budget.remaining_at(t_roll), limit);
        prop_assert_eq!(budget.time_until_rollover(t_roll), Duration::ZERO);
        prop_assert_eq!(budget.try_charge(t_roll, limit), Ok(()));
        prop_assert_eq!(budget.charged_in_window(), limit);
    }

    #[test]
    fn u64_max_overflow_and_oversized_charges_fail_closed(
        first in 1u64..=1_000_000u64,
        limit in 1u64..=1_000_000u64,
        excess in 1u64..=1_000_000u64,
    ) {
        // Overflow guard at u64::MAX limit.
        let mut max_budget = FuelRateBudget::new(u64::MAX);
        let t0 = Instant::now();
        prop_assert_eq!(max_budget.try_charge(t0, first), Ok(()));
        let overflow_req = u64::MAX - first + 1;
        let err = max_budget.try_charge(t0, overflow_req);
        prop_assert!(err.is_err());
        prop_assert_eq!(max_budget.charged_in_window(), first);
        prop_assert_eq!(max_budget.refusal_count(), 1);

        // Single charge larger than limit fails in both initial and rolled windows.
        let mut bounded = FuelRateBudget::new(limit);
        let oversized = limit + excess;
        let r1 = bounded.try_charge(t0, oversized);
        let r2 = bounded.try_charge(t0 + FUEL_RATE_WINDOW, oversized);
        prop_assert!(r1.is_err());
        prop_assert!(r2.is_err());
        if let Err(refusal) = r1 {
            prop_assert!(refusal.exceeds_limit_alone());
            prop_assert_eq!(refusal.deficit(), excess);
        }
        prop_assert_eq!(bounded.total_charged(), 0);
        prop_assert_eq!(bounded.refusal_count(), 2);
    }
}
