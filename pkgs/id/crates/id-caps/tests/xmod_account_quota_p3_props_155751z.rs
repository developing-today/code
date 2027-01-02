//! Pass-3 property-based tests for `id_caps::account_quota` (#1067, F12.10).
//!
//! Pins preflight/mutation agreement (`would_admit`, `remaining_at` vs.
//! `try_charge`), `time_until_rollover` bounds including backwards timestamps,
//! zero-fuel charge idempotence, `AccountQuotas::validate` offender reporting,
//! `FuelRateRefusal` arithmetic and `Display` contracts, `total_charged`
//! saturation across `u64::MAX` windows, and nanosecond rollover boundaries.

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_would_admit_and_remaining_at_exactly_predict_try_charge(
        limit in prop_oneof![
            1 => Just(0_u64),
            8 => 1_u64..=1_000_000_u64,
            1 => Just(u64::MAX),
        ],
        ops in prop::collection::vec(
            (
                0_u64..=6_000_u64,
                prop_oneof![
                    8 => 0_u64..=250_000_u64,
                    2 => any::<u64>(),
                ],
            ),
            1..=48,
        ),
    ) {
        let base = Instant::now();
        let mut budget = FuelRateBudget::new(limit);

        for (offset_ms, fuel) in ops {
            let now = base + Duration::from_millis(offset_ms);
            let predicted_rem = budget.remaining_at(now);
            let predicted_admit = budget.would_admit(now, fuel);
            prop_assert_eq!(predicted_admit, fuel <= predicted_rem);

            let prev_total = budget.total_charged();
            let prev_refusals = budget.refusal_count();
            let res = budget.try_charge(now, fuel);
            prop_assert_eq!(res.is_ok(), predicted_admit);

            match res {
                Ok(()) => {
                    prop_assert_eq!(budget.remaining_in_window(), predicted_rem - fuel);
                    prop_assert_eq!(budget.total_charged(), prev_total.saturating_add(fuel));
                    prop_assert_eq!(budget.refusal_count(), prev_refusals);
                }
                Err(refusal) => {
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(refusal.remaining_in_window(), predicted_rem);
                    prop_assert_eq!(refusal.deficit(), fuel - predicted_rem);
                    prop_assert!(refusal.deficit() >= 1);
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                    prop_assert_eq!(budget.total_charged(), prev_total);
                    prop_assert_eq!(budget.refusal_count(), prev_refusals + 1);
                }
            }
        }
    }

    #[test]
    fn prop_time_until_rollover_bounds_and_backwards_clock_behavior(
        limit in 1_u64..=10_000_u64,
        first_charge in 0_u64..=10_000_u64,
        t0_ms in 0_u64..=4_000_u64,
        t1_ms in 0_u64..=6_000_u64,
    ) {
        let base = Instant::now();
        let t0 = base + Duration::from_millis(t0_ms);
        let t1 = base + Duration::from_millis(t1_ms);

        let mut budget = FuelRateBudget::new(limit);
        prop_assert_eq!(budget.time_until_rollover(t1), Duration::ZERO);
        prop_assert_eq!(budget.remaining_at(t1), limit);

        let _ = budget.try_charge(t0, first_charge);

        if t1_ms < t0_ms {
            prop_assert_eq!(budget.time_until_rollover(t1), FUEL_RATE_WINDOW);
            prop_assert_eq!(budget.remaining_at(t1), budget.remaining_in_window());
        } else {
            let elapsed = Duration::from_millis(t1_ms - t0_ms);
            if elapsed < FUEL_RATE_WINDOW {
                let expected_wait = FUEL_RATE_WINDOW.saturating_sub(elapsed);
                prop_assert_eq!(budget.time_until_rollover(t1), expected_wait);
                prop_assert!(budget.time_until_rollover(t1) > Duration::ZERO);
                prop_assert_eq!(budget.remaining_at(t1), budget.remaining_in_window());
            } else {
                prop_assert_eq!(budget.time_until_rollover(t1), Duration::ZERO);
                prop_assert_eq!(budget.remaining_at(t1), limit);
            }
        }
    }

    #[test]
    fn prop_zero_fuel_charge_always_admitted_and_preserves_totals(
        limit in prop_oneof![
            1 => Just(0_u64),
            8 => 1_u64..=100_000_u64,
            1 => Just(u64::MAX),
        ],
        initial_fuel in 0_u64..=100_000_u64,
        t1_ms in 0_u64..=2_500_u64,
    ) {
        let base = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        let _ = budget.try_charge(base, initial_fuel);

        let before_charged = budget.charged_in_window();
        let before_total = budget.total_charged();
        let before_refusals = budget.refusal_count();

        let t1 = base + Duration::from_millis(t1_ms);
        prop_assert!(budget.would_admit(t1, 0));
        prop_assert_eq!(budget.try_charge(t1, 0), Ok(()));
        prop_assert_eq!(budget.total_charged(), before_total);
        prop_assert_eq!(budget.refusal_count(), before_refusals);
        if t1_ms >= 1_000 {
            prop_assert_eq!(budget.charged_in_window(), 0);
        } else {
            prop_assert_eq!(budget.charged_in_window(), before_charged);
        }
    }

    #[test]
    fn prop_account_quotas_validate_iff_all_fields_nonzero_and_error_names_offender(
        max_worlds in prop_oneof![1 => Just(0_u32), 3 => 1_u32..=1_000_u32],
        max_storage_bytes in prop_oneof![1 => Just(0_u64), 3 => 1_u64..=1_000_000_u64],
        max_fuel_per_second in prop_oneof![1 => Just(0_u64), 3 => 1_u64..=1_000_000_u64],
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let budget = quotas.fuel_budget();
        prop_assert_eq!(budget.limit_per_second(), max_fuel_per_second);
        prop_assert_eq!(budget.charged_in_window(), 0);
        prop_assert_eq!(budget.total_charged(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);

        let res = quotas.validate();
        let all_nonzero = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(res.is_ok(), all_nonzero);

        if let Err(err) = res {
            let msg = format!("{err}");
            if max_worlds == 0 {
                prop_assert!(msg.contains("world"));
            } else if max_storage_bytes == 0 {
                prop_assert!(msg.contains("storage"));
            } else {
                prop_assert!(msg.contains("fuel-per-second"));
            }
        }
    }

    #[test]
    fn prop_refusal_display_and_arithmetic_invariants(
        limit_per_second in any::<u64>(),
        charged_in_window in any::<u64>(),
        requested_fuel in any::<u64>(),
    ) {
        let refusal = FuelRateRefusal {
            limit_per_second,
            charged_in_window,
            requested_fuel,
        };
        let rem = refusal.remaining_in_window();
        let deficit = refusal.deficit();
        prop_assert!(rem <= limit_per_second);
        prop_assert!(deficit <= requested_fuel);
        if refusal.exceeds_limit_alone() {
            prop_assert!(deficit >= 1);
        }
        let expected_display = format!(
            "account is at its fuel rate: {charged_in_window} charged + {requested_fuel} requested exceeds the {limit_per_second}-fuel-per-second quota"
        );
        prop_assert_eq!(format!("{refusal}"), expected_display);
    }

    #[test]
    fn prop_total_charged_saturates_without_panic_across_max_windows(
        second_charge in 1_u64..=u64::MAX,
    ) {
        let t0 = Instant::now();
        let mut budget = FuelRateBudget::new(u64::MAX);
        prop_assert_eq!(budget.try_charge(t0, u64::MAX), Ok(()));
        prop_assert_eq!(budget.total_charged(), u64::MAX);

        let t1 = t0 + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.try_charge(t1, second_charge), Ok(()));
        prop_assert_eq!(budget.charged_in_window(), second_charge);
        prop_assert_eq!(budget.total_charged(), u64::MAX);
        prop_assert_eq!(budget.refusal_count(), 0);
    }

    #[test]
    fn prop_exact_rollover_boundary_nanosecond_precision(
        limit in 1_u64..=1_000_000_u64,
    ) {
        let t0 = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        prop_assert_eq!(budget.try_charge(t0, limit), Ok(()));

        let just_before = t0 + FUEL_RATE_WINDOW - Duration::from_nanos(1);
        prop_assert_eq!(budget.remaining_at(just_before), 0);
        prop_assert!(!budget.would_admit(just_before, 1));
        prop_assert_eq!(
            budget.time_until_rollover(just_before),
            Duration::from_nanos(1)
        );
        prop_assert!(budget.try_charge(just_before, 1).is_err());
        prop_assert_eq!(budget.refusal_count(), 1);

        let exact_boundary = t0 + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.remaining_at(exact_boundary), limit);
        prop_assert!(budget.would_admit(exact_boundary, limit));
        prop_assert_eq!(budget.time_until_rollover(exact_boundary), Duration::ZERO);
        prop_assert_eq!(budget.try_charge(exact_boundary, limit), Ok(()));
        prop_assert_eq!(budget.charged_in_window(), limit);
        prop_assert_eq!(budget.total_charged(), limit.saturating_mul(2));
    }
}
