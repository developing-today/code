//! Property-based integration tests for [`id_caps::account_quota`].
//!
//! Run 189 (`061336z`) additive audit batch (`Refs #1068, #21984, #20785, #4403, #25105, #21495`).

use std::error::Error as _;
use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_account_quotas_validate_iff_all_fields_nonzero_and_fuel_budget_matches(
        max_worlds in prop_oneof![1 => Just(0u32), 4 => 1u32..=10_000u32, 1 => Just(u32::MAX)],
        max_storage_bytes in prop_oneof![1 => Just(0u64), 4 => 1u64..=10_000_000u64, 1 => Just(u64::MAX)],
        max_fuel_per_second in prop_oneof![1 => Just(0u64), 4 => 1u64..=10_000_000u64, 1 => Just(u64::MAX)],
    ) {
        let default_q = AccountQuotas::default();
        prop_assert_eq!(default_q.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
        prop_assert_eq!(default_q.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
        prop_assert_eq!(default_q.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
        prop_assert!(default_q.validate().is_ok());
        prop_assert_eq!(
            FuelRateBudget::default().limit_per_second(),
            DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
        );

        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let all_nonzero = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), all_nonzero);

        let budget = quotas.fuel_budget();
        prop_assert_eq!(budget.limit_per_second(), max_fuel_per_second);
        prop_assert_eq!(budget.charged_in_window(), 0);
        prop_assert_eq!(budget.total_charged(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);
        prop_assert_eq!(budget.remaining_in_window(), max_fuel_per_second);
    }

    #[test]
    fn prop_fuel_rate_refusal_arithmetic_and_display_error_contract(
        limit_per_second in any::<u64>(),
        charged_in_window in any::<u64>(),
        requested_fuel in any::<u64>(),
    ) {
        let refusal = FuelRateRefusal {
            limit_per_second,
            charged_in_window,
            requested_fuel,
        };

        let expected_rem = limit_per_second.saturating_sub(charged_in_window);
        prop_assert_eq!(refusal.remaining_in_window(), expected_rem);
        prop_assert_eq!(refusal.deficit(), requested_fuel.saturating_sub(expected_rem));
        prop_assert_eq!(
            refusal.exceeds_limit_alone(),
            requested_fuel > limit_per_second
        );

        let rendered = refusal.to_string();
        prop_assert!(rendered.contains(&charged_in_window.to_string()));
        prop_assert!(rendered.contains(&requested_fuel.to_string()));
        prop_assert!(rendered.contains(&limit_per_second.to_string()));
        prop_assert!(refusal.source().is_none());
    }

    #[test]
    fn prop_preflight_would_admit_and_remaining_at_match_try_charge_across_rollovers(
        limit in prop_oneof![
            1 => Just(0u64),
            8 => 1u64..=100_000u64,
            1 => Just(u64::MAX),
        ],
        steps in prop::collection::vec(
            (
                prop_oneof![8 => 0u64..=50_000u64, 2 => any::<u64>()],
                0u64..=2_500u64,
            ),
            1..=32,
        ),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();

        for (fuel, step_ms) in steps {
            now += Duration::from_millis(step_ms);

            // Non-mutating preflight helpers must exactly predict try_charge admission.
            let pre_remaining = budget.remaining_at(now);
            let pre_admit = budget.would_admit(now, fuel);
            prop_assert_eq!(pre_admit, fuel <= pre_remaining);

            let prev_total = budget.total_charged();
            let prev_refusals = budget.refusal_count();
            let outcome = budget.try_charge(now, fuel);
            prop_assert_eq!(outcome.is_ok(), pre_admit);

            match outcome {
                Ok(()) => {
                    prop_assert_eq!(budget.remaining_in_window(), pre_remaining - fuel);
                    prop_assert_eq!(budget.total_charged(), prev_total.saturating_add(fuel));
                    prop_assert_eq!(budget.refusal_count(), prev_refusals);
                    prop_assert!(budget.charged_in_window() <= limit);
                }
                Err(refusal) => {
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(refusal.remaining_in_window(), pre_remaining);
                    prop_assert!(refusal.deficit() > 0);
                    prop_assert_eq!(budget.total_charged(), prev_total);
                    prop_assert_eq!(budget.refusal_count(), prev_refusals + 1);
                }
            }
        }
    }

    #[test]
    fn prop_time_until_rollover_monotonicity_and_backwards_clock_safety(
        limit in 1u64..=10_000u64,
        charge in 1u64..=10_000u64,
        offset_a_ms in 0u64..=2_000u64,
        offset_b_ms in 0u64..=2_000u64,
        back_ms in 1u64..=500u64,
    ) {
        let base = Instant::now();
        let anchor = base + Duration::from_millis(500);
        let mut budget = FuelRateBudget::new(limit);

        // Before any window opens, rollover wait is zero and full limit is available.
        prop_assert_eq!(budget.time_until_rollover(anchor), Duration::ZERO);
        prop_assert_eq!(budget.remaining_at(anchor), limit);

        let _ = budget.try_charge(anchor, charge.min(limit));

        // Backwards timestamp returns full FUEL_RATE_WINDOW wait and stays in current window.
        let earlier = anchor - Duration::from_millis(back_ms);
        prop_assert_eq!(budget.time_until_rollover(earlier), FUEL_RATE_WINDOW);
        prop_assert_eq!(budget.remaining_at(earlier), budget.remaining_in_window());

        // Forward timestamps monotonically decrease time_until_rollover down to ZERO.
        let lo = offset_a_ms.min(offset_b_ms);
        let hi = offset_a_ms.max(offset_b_ms);
        let wait_lo = budget.time_until_rollover(anchor + Duration::from_millis(lo));
        let wait_hi = budget.time_until_rollover(anchor + Duration::from_millis(hi));
        prop_assert!(wait_hi <= wait_lo);
        prop_assert!(wait_lo <= FUEL_RATE_WINDOW);

        // At or beyond FUEL_RATE_WINDOW, wait is ZERO and remaining_at resets to limit.
        let at_rollover = anchor + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.time_until_rollover(at_rollover), Duration::ZERO);
        prop_assert_eq!(budget.remaining_at(at_rollover), limit);
    }

    #[test]
    fn prop_zero_limit_and_u64_max_boundary_invariants(
        nonzero_fuel in 1u64..=u64::MAX,
    ) {
        let now = Instant::now();

        let mut zero_budget = FuelRateBudget::new(0);
        prop_assert!(zero_budget.try_charge(now, 0).is_ok());
        match zero_budget.try_charge(now, nonzero_fuel) {
            Err(refusal) => {
                prop_assert!(refusal.exceeds_limit_alone());
                prop_assert_eq!(refusal.remaining_in_window(), 0);
                prop_assert_eq!(refusal.deficit(), nonzero_fuel);
            }
            Ok(()) => prop_assert!(false, "zero-limit budget must refuse nonzero fuel"),
        }

        let mut max_budget = FuelRateBudget::new(u64::MAX);
        prop_assert!(max_budget.try_charge(now, u64::MAX).is_ok());
        prop_assert!(max_budget.try_charge(now, nonzero_fuel).is_err());
        prop_assert_eq!(max_budget.charged_in_window(), u64::MAX);
        prop_assert_eq!(max_budget.total_charged(), u64::MAX);
    }
}
