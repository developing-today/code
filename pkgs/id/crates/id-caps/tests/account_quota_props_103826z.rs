//! Property-based integration tests for `id_caps::account_quota`
//! (`pkgs/id/crates/id-caps/src/account_quota.rs`).
//!
//! Covers `AccountQuotas::validate` nonzero invariants, `FuelRateBudget`
//! preflight/charge agreement (`would_admit` vs `try_charge`), atomic refusal
//! accounting, fixed-window rollover boundaries, backwards-clock safety,
//! `u64::MAX` overflow resistance, and `FuelRateRefusal` helper and `Display`
//! invariants.

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_account_quotas_validate_iff_every_field_nonzero(
        max_worlds in 0_u32..=16,
        max_storage_bytes in 0_u64..=1024,
        max_fuel_per_second in 0_u64..=1024,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let all_nonzero =
            max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), all_nonzero);
        prop_assert_eq!(quotas.fuel_budget().limit_per_second(), max_fuel_per_second);
    }

    #[test]
    fn prop_fuel_budget_invariants_and_preflight_agree_across_charge_sequences(
        limit in 1_u64..=5_000,
        ops in proptest::collection::vec((0_u64..=1_500, 0_u64..=6_000), 1..=25),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();
        let mut expected_total = 0_u64;
        let mut expected_refusals = 0_u64;

        for (dt_ms, fuel) in ops {
            now += Duration::from_millis(dt_ms);
            let preflight = budget.would_admit(now, fuel);
            let rem_before = budget.remaining_at(now);
            prop_assert_eq!(preflight, fuel <= rem_before);

            let res = budget.try_charge(now, fuel);
            prop_assert_eq!(res.is_ok(), preflight);

            match res {
                Ok(()) => {
                    expected_total = expected_total.saturating_add(fuel);
                }
                Err(refusal) => {
                    expected_refusals = expected_refusals.saturating_add(1);
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(refusal.charged_in_window, budget.charged_in_window());
                    prop_assert_eq!(
                        refusal.remaining_in_window(),
                        limit.saturating_sub(refusal.charged_in_window)
                    );
                    prop_assert_eq!(
                        refusal.remaining_in_window().saturating_add(refusal.deficit()),
                        fuel
                    );
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                }
            }

            prop_assert!(budget.charged_in_window() <= limit);
            prop_assert_eq!(
                budget.remaining_in_window(),
                limit.saturating_sub(budget.charged_in_window())
            );
            prop_assert_eq!(budget.total_charged(), expected_total);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }
    }

    #[test]
    fn prop_exact_rollover_boundary_resets_allowance_at_one_second(
        limit in 2_u64..=10_000,
        second_charge in 1_u64..=10_000,
    ) {
        let t0 = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        prop_assert_eq!(budget.time_until_rollover(t0), Duration::ZERO);

        budget
            .try_charge(t0, limit)
            .map_err(|err| TestCaseError::fail(format!("initial full charge failed: {err}")))?;
        prop_assert_eq!(budget.remaining_in_window(), 0);

        let almost = t0 + Duration::from_millis(999);
        prop_assert_eq!(budget.time_until_rollover(almost), Duration::from_millis(1));
        prop_assert!(!budget.would_admit(almost, 1));
        prop_assert!(budget.try_charge(almost, 1).is_err());

        let rolled = t0 + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.time_until_rollover(rolled), Duration::ZERO);
        prop_assert_eq!(budget.remaining_at(rolled), limit);

        let charge_next = second_charge.min(limit);
        prop_assert!(budget.would_admit(rolled, charge_next));
        budget
            .try_charge(rolled, charge_next)
            .map_err(|err| TestCaseError::fail(format!("post-rollover charge failed: {err}")))?;
        prop_assert_eq!(budget.charged_in_window(), charge_next);
    }

    #[test]
    fn prop_backwards_timestamp_stays_in_current_window_and_overflow_fails_closed(
        limit in 10_u64..=10_000,
        first_charge in 1_u64..=10_000,
        back_ms in 1_u64..=5_000,
    ) {
        let base = Instant::now();
        let t_start = base + Duration::from_millis(back_ms);
        let mut budget = FuelRateBudget::new(limit);
        let initial = first_charge.min(limit);

        budget
            .try_charge(t_start, initial)
            .map_err(|err| TestCaseError::fail(format!("initial charge failed: {err}")))?;

        let rem = budget.remaining_in_window();
        prop_assert_eq!(budget.remaining_at(base), rem);
        prop_assert_eq!(budget.time_until_rollover(base), FUEL_RATE_WINDOW);

        // Overflowing u64::MAX must fail closed without mutating charged_in_window.
        let overflow_res = budget.try_charge(base, u64::MAX);
        prop_assert!(overflow_res.is_err());
        prop_assert_eq!(budget.charged_in_window(), initial);
    }

    #[test]
    fn prop_refusal_display_mentions_charged_requested_and_limit(
        limit_per_second in 1_u64..=100_000,
        charged_in_window in 0_u64..=100_000,
        requested_fuel in 1_u64..=100_000,
    ) {
        let refusal = FuelRateRefusal {
            limit_per_second,
            charged_in_window,
            requested_fuel,
        };
        let text = format!("{refusal}");
        prop_assert!(text.contains(&charged_in_window.to_string()));
        prop_assert!(text.contains(&requested_fuel.to_string()));
        prop_assert!(text.contains(&limit_per_second.to_string()));
    }
}
