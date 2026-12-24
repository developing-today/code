//! Contract tests for `id_caps::account_quota` (`AccountQuotas`,
//! `FuelRateBudget`, `FuelRateRefusal`) verifying the per-account quota
//! policy and fixed-window fuel-rate accounting against `WANTS_PROTOCOL.md`.
//!
//! Refs #20792, #20785, #28216.

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use proptest::prelude::*;

const fn assert_is_std_error<E: std::error::Error>(_: &E) {}

#[test]
fn account_quotas_defaults_match_constants_and_validate() {
    let quotas = AccountQuotas::default();
    assert_eq!(quotas.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
    assert_eq!(quotas.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
    assert_eq!(
        quotas.max_fuel_per_second,
        DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
    );
    assert_eq!(DEFAULT_ACCOUNT_MAX_WORLDS, 16);
    assert_eq!(DEFAULT_ACCOUNT_MAX_STORAGE_BYTES, 1024 * 1024 * 1024);
    assert_eq!(DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, 100_000_000);
    assert_eq!(FUEL_RATE_WINDOW, Duration::from_secs(1));
    assert!(quotas.validate().is_ok());
}

#[test]
fn account_quotas_validate_rejects_each_zero_field_with_named_reason() {
    let base = AccountQuotas::default();

    let zero_worlds = AccountQuotas {
        max_worlds: 0,
        ..base
    };
    let worlds_err = zero_worlds.validate();
    assert!(worlds_err.is_err());
    if let Err(err) = worlds_err {
        assert!(format!("{err}").contains("world"));
    }

    let zero_storage = AccountQuotas {
        max_storage_bytes: 0,
        ..base
    };
    let storage_err = zero_storage.validate();
    assert!(storage_err.is_err());
    if let Err(err) = storage_err {
        assert!(format!("{err}").contains("storage"));
    }

    let zero_fuel = AccountQuotas {
        max_fuel_per_second: 0,
        ..base
    };
    let fuel_err = zero_fuel.validate();
    assert!(fuel_err.is_err());
    if let Err(err) = fuel_err {
        assert!(format!("{err}").contains("fuel-per-second"));
    }
}

#[test]
fn account_quotas_fuel_budget_inherits_limit_and_starts_empty() {
    let quotas = AccountQuotas {
        max_worlds: 4,
        max_storage_bytes: 4096,
        max_fuel_per_second: 50_000,
    };
    let budget = quotas.fuel_budget();
    assert_eq!(budget.limit_per_second(), 50_000);
    assert_eq!(budget.charged_in_window(), 0);
    assert_eq!(budget.total_charged(), 0);
    assert_eq!(budget.refusal_count(), 0);

    let default_budget = FuelRateBudget::default();
    assert_eq!(
        default_budget.limit_per_second(),
        DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
    );
    assert_eq!(default_budget.charged_in_window(), 0);
    assert_eq!(default_budget.total_charged(), 0);
    assert_eq!(default_budget.refusal_count(), 0);
}

#[test]
fn fuel_rate_budget_window_rolls_at_exact_one_second_boundary() {
    let mut budget = FuelRateBudget::new(1_000);
    let t0 = Instant::now();

    assert_eq!(budget.try_charge(t0, 600), Ok(()));
    assert_eq!(budget.charged_in_window(), 600);
    assert_eq!(budget.total_charged(), 600);

    let just_before_rollover = t0 + Duration::from_millis(999);
    assert_eq!(
        budget.try_charge(just_before_rollover, 500),
        Err(FuelRateRefusal {
            limit_per_second: 1_000,
            charged_in_window: 600,
            requested_fuel: 500,
        })
    );
    assert_eq!(budget.charged_in_window(), 600);
    assert_eq!(budget.total_charged(), 600);
    assert_eq!(budget.refusal_count(), 1);

    let exact_rollover = t0 + FUEL_RATE_WINDOW;
    assert_eq!(budget.try_charge(exact_rollover, 500), Ok(()));
    assert_eq!(budget.charged_in_window(), 500);
    assert_eq!(budget.total_charged(), 1_100);
    assert_eq!(budget.refusal_count(), 1);
}

#[test]
fn fuel_rate_budget_backwards_timestamp_stays_in_current_window() {
    let mut budget = FuelRateBudget::new(1_000);
    let earlier = Instant::now();
    let later = earlier + Duration::from_secs(5);

    assert_eq!(budget.try_charge(later, 800), Ok(()));
    assert_eq!(budget.charged_in_window(), 800);

    // Backwards timestamp must not panic or open a fresh free window.
    assert_eq!(
        budget.try_charge(earlier, 300),
        Err(FuelRateRefusal {
            limit_per_second: 1_000,
            charged_in_window: 800,
            requested_fuel: 300,
        })
    );
    assert_eq!(budget.charged_in_window(), 800);
    assert_eq!(budget.total_charged(), 800);
    assert_eq!(budget.refusal_count(), 1);

    // A charge that fits within the remaining window still succeeds.
    assert_eq!(budget.try_charge(earlier, 200), Ok(()));
    assert_eq!(budget.charged_in_window(), 1_000);
    assert_eq!(budget.total_charged(), 1_000);
    assert_eq!(budget.refusal_count(), 1);
}

#[test]
fn fuel_rate_refusal_display_and_std_error_contract() {
    let refusal = FuelRateRefusal {
        limit_per_second: 1_000,
        charged_in_window: 750,
        requested_fuel: 400,
    };
    assert_is_std_error(&refusal);

    let msg = format!("{refusal}");
    assert!(msg.contains("750"));
    assert!(msg.contains("400"));
    assert!(msg.contains("1000"));
    assert!(msg.contains("fuel-per-second quota"));
}

#[test]
fn fuel_rate_budget_zero_limit_allows_zero_and_refuses_nonzero() {
    let mut budget = FuelRateBudget::new(0);
    let t0 = Instant::now();

    assert_eq!(budget.limit_per_second(), 0);
    assert_eq!(budget.try_charge(t0, 0), Ok(()));
    assert_eq!(budget.charged_in_window(), 0);
    assert_eq!(budget.refusal_count(), 0);

    assert_eq!(
        budget.try_charge(t0, 1),
        Err(FuelRateRefusal {
            limit_per_second: 0,
            charged_in_window: 0,
            requested_fuel: 1,
        })
    );
    assert_eq!(budget.charged_in_window(), 0);
    assert_eq!(budget.total_charged(), 0);
    assert_eq!(budget.refusal_count(), 1);
}

#[test]
fn fuel_rate_budget_handles_u64_max_overflow_and_total_saturation() {
    let t0 = Instant::now();

    // Overflow on checked_add inside a window must refuse cleanly without panicking.
    let mut budget = FuelRateBudget::new(u64::MAX);
    assert_eq!(budget.try_charge(t0, 10), Ok(()));
    assert_eq!(
        budget.try_charge(t0, u64::MAX),
        Err(FuelRateRefusal {
            limit_per_second: u64::MAX,
            charged_in_window: 10,
            requested_fuel: u64::MAX,
        })
    );
    assert_eq!(budget.charged_in_window(), 10);
    assert_eq!(budget.total_charged(), 10);
    assert_eq!(budget.refusal_count(), 1);

    // Lifetime total_charged saturates at u64::MAX across windows.
    let mut saturating = FuelRateBudget::new(u64::MAX);
    assert_eq!(saturating.try_charge(t0, u64::MAX), Ok(()));
    assert_eq!(
        saturating.try_charge(t0 + FUEL_RATE_WINDOW, 42),
        Ok(())
    );
    assert_eq!(saturating.charged_in_window(), 42);
    assert_eq!(saturating.total_charged(), u64::MAX);
}

proptest! {
    #[test]
    fn prop_account_quotas_validate_iff_all_fields_nonzero(
        max_worlds in 0u32..=128,
        max_storage_bytes in 0u64..=128,
        max_fuel_per_second in 0u64..=128,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), expected_ok);
    }

    #[test]
    fn prop_fuel_rate_budget_preserves_invariants_across_charge_sequences(
        limit in 1u64..=10_000,
        ops in prop::collection::vec((0u64..=2_000, 0u64..=12_000), 1..40),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();

        for (dt_ms, fuel) in ops {
            now += Duration::from_millis(dt_ms);
            let prev_total = budget.total_charged();
            let prev_refusals = budget.refusal_count();

            match budget.try_charge(now, fuel) {
                Ok(()) => {
                    prop_assert!(budget.charged_in_window() <= limit);
                    prop_assert_eq!(budget.total_charged(), prev_total.saturating_add(fuel));
                    prop_assert_eq!(budget.refusal_count(), prev_refusals);
                }
                Err(refusal) => {
                    prop_assert!(budget.charged_in_window() <= limit);
                    prop_assert_eq!(budget.total_charged(), prev_total);
                    prop_assert_eq!(budget.refusal_count(), prev_refusals + 1);
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.charged_in_window, budget.charged_in_window());
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                }
            }
        }
    }
}
