//! Property-based tests for `id_caps::account_quota`.

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn account_quotas_validate_iff_all_fields_are_nonzero(
        max_worlds in any::<u32>(),
        max_storage_bytes in any::<u64>(),
        max_fuel_per_second in any::<u64>(),
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), expected_ok);
        prop_assert_eq!(quotas.fuel_budget().limit_per_second(), max_fuel_per_second);
    }

    #[test]
    fn default_account_quotas_match_constants_and_validate(_dummy in 0_u8..1_u8) {
        let defaults = AccountQuotas::default();
        prop_assert_eq!(defaults.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
        prop_assert_eq!(defaults.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
        prop_assert_eq!(defaults.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
        prop_assert!(defaults.validate().is_ok());
        prop_assert_eq!(
            FuelRateBudget::default().limit_per_second(),
            DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
        );
    }

    #[test]
    fn single_window_charge_sequence_preserves_invariants(
        limit in 1_u64..=10_000_u64,
        charges in prop::collection::vec(0_u64..=15_000_u64, 1..=25),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let mut expected_in_window = 0_u64;
        let mut expected_total = 0_u64;
        let mut expected_refusals = 0_u64;

        for fuel in charges {
            let res = budget.try_charge(t0, fuel);
            if let Some(next) = expected_in_window.checked_add(fuel).filter(|&n| n <= limit) {
                prop_assert_eq!(res, Ok(()));
                expected_in_window = next;
                expected_total = expected_total.saturating_add(fuel);
            } else {
                expected_refusals += 1;
                prop_assert_eq!(
                    res,
                    Err(FuelRateRefusal {
                        limit_per_second: limit,
                        charged_in_window: expected_in_window,
                        requested_fuel: fuel,
                    })
                );
            }
            prop_assert!(budget.charged_in_window() <= limit);
            prop_assert_eq!(budget.charged_in_window(), expected_in_window);
            prop_assert_eq!(budget.total_charged(), expected_total);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }
    }

    #[test]
    fn window_rolls_at_exact_fuel_rate_window_boundary(
        limit in 1_u64..=5_000_u64,
        within_ms in 0_u64..1_000_u64,
        extra_ms in 0_u64..=5_000_u64,
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();

        // Fill window completely at t0.
        prop_assert_eq!(budget.try_charge(t0, limit), Ok(()));
        prop_assert_eq!(budget.charged_in_window(), limit);

        // Any nonzero charge strictly before FUEL_RATE_WINDOW is refused.
        let t_before = t0 + Duration::from_millis(within_ms);
        prop_assert_eq!(
            budget.try_charge(t_before, 1),
            Err(FuelRateRefusal {
                limit_per_second: limit,
                charged_in_window: limit,
                requested_fuel: 1,
            })
        );
        prop_assert_eq!(budget.refusal_count(), 1);

        // At or after FUEL_RATE_WINDOW, the window rolls over and accepts up to limit.
        let t_after = t0 + FUEL_RATE_WINDOW + Duration::from_millis(extra_ms);
        prop_assert_eq!(budget.try_charge(t_after, limit), Ok(()));
        prop_assert_eq!(budget.charged_in_window(), limit);
        prop_assert_eq!(budget.total_charged(), limit.saturating_mul(2));
    }

    #[test]
    fn backwards_timestamp_never_opens_free_window_or_panics(
        limit in 1_u64..=5_000_u64,
        back_ms in 1_u64..=5_000_u64,
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t_origin = Instant::now();
        let t_later = t_origin + Duration::from_secs(10);
        let t_earlier = t_later - Duration::from_millis(back_ms);

        prop_assert_eq!(budget.try_charge(t_later, limit), Ok(()));
        prop_assert_eq!(
            budget.try_charge(t_earlier, 1),
            Err(FuelRateRefusal {
                limit_per_second: limit,
                charged_in_window: limit,
                requested_fuel: 1,
            })
        );
        prop_assert_eq!(budget.charged_in_window(), limit);
        prop_assert_eq!(budget.refusal_count(), 1);
    }

    #[test]
    fn overflowing_or_oversized_charge_is_always_refused_without_mutation(
        limit in 1_u64..=u64::MAX - 1,
        precharge in 0_u64..=100_u64,
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let initial = precharge.min(limit);
        prop_assert_eq!(budget.try_charge(t0, initial), Ok(()));

        let res = budget.try_charge(t0, u64::MAX);
        prop_assert_eq!(
            res,
            Err(FuelRateRefusal {
                limit_per_second: limit,
                charged_in_window: initial,
                requested_fuel: u64::MAX,
            })
        );
        prop_assert_eq!(budget.charged_in_window(), initial);
        prop_assert_eq!(budget.total_charged(), initial);
        prop_assert_eq!(budget.refusal_count(), 1);
    }
}
