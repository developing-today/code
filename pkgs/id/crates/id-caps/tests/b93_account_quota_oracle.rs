#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};

#[test]
fn default_account_quotas_validate_and_reject_zero_fields() {
    let defaults = AccountQuotas::default();
    assert_eq!(defaults.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
    assert_eq!(
        defaults.max_storage_bytes,
        DEFAULT_ACCOUNT_MAX_STORAGE_BYTES
    );
    assert_eq!(
        defaults.max_fuel_per_second,
        DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
    );
    assert!(defaults.validate().is_ok());

    let zero_worlds = AccountQuotas {
        max_worlds: 0,
        ..defaults
    };
    assert!(zero_worlds.validate().is_err());

    let zero_storage = AccountQuotas {
        max_storage_bytes: 0,
        ..defaults
    };
    assert!(zero_storage.validate().is_err());

    let zero_fuel = AccountQuotas {
        max_fuel_per_second: 0,
        ..defaults
    };
    assert!(zero_fuel.validate().is_err());
}

#[test]
fn fuel_budget_refuses_whole_charge_without_mutating_charged_total() {
    let mut budget = FuelRateBudget::new(100);
    let t0 = Instant::now();

    assert!(budget.try_charge(t0, 60).is_ok());
    assert_eq!(budget.charged_in_window(), 60);
    assert_eq!(budget.total_charged(), 60);
    assert_eq!(budget.refusal_count(), 0);

    let err = budget
        .try_charge(t0 + Duration::from_millis(200), 41)
        .unwrap_err();
    assert_eq!(
        err,
        FuelRateRefusal {
            limit_per_second: 100,
            charged_in_window: 60,
            requested_fuel: 41,
        }
    );
    assert_eq!(budget.charged_in_window(), 60);
    assert_eq!(budget.total_charged(), 60);
    assert_eq!(budget.refusal_count(), 1);
    assert!(
        budget
            .try_charge(t0 + Duration::from_millis(500), 40)
            .is_ok()
    );
    assert_eq!(budget.charged_in_window(), 100);
}

#[test]
fn fuel_budget_rolls_window_only_after_full_duration() {
    let quotas = AccountQuotas {
        max_worlds: 2,
        max_storage_bytes: 1024,
        max_fuel_per_second: 50,
    };
    let mut budget = quotas.fuel_budget();
    let t0 = Instant::now();

    assert!(budget.try_charge(t0, 50).is_ok());
    assert!(
        budget
            .try_charge(t0 + Duration::from_millis(999), 1)
            .is_err()
    );
    assert!(budget.try_charge(t0 + FUEL_RATE_WINDOW, 50).is_ok());
    assert_eq!(budget.charged_in_window(), 50);
    assert_eq!(budget.total_charged(), 100);
    assert_eq!(budget.refusal_count(), 1);
}
