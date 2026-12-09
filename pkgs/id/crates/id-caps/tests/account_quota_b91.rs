#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};

#[test]
fn account_quotas_defaults_validate_and_zero_fields_fail() {
    let defaults = AccountQuotas::default();
    assert_eq!(defaults.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
    assert_eq!(defaults.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
    assert_eq!(
        defaults.max_fuel_per_second,
        DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
    );
    assert!(defaults.validate().is_ok());

    let mut bad_worlds = defaults;
    bad_worlds.max_worlds = 0;
    assert!(bad_worlds.validate().is_err());

    let mut bad_storage = defaults;
    bad_storage.max_storage_bytes = 0;
    assert!(bad_storage.validate().is_err());

    let mut bad_fuel = defaults;
    bad_fuel.max_fuel_per_second = 0;
    assert!(bad_fuel.validate().is_err());
}

#[test]
fn fuel_rate_budget_enforces_limit_and_refuses_without_charging() {
    let mut budget = FuelRateBudget::new(100);
    let t0 = Instant::now();

    assert!(budget.try_charge(t0, 60).is_ok());
    assert_eq!(budget.charged_in_window(), 60);
    assert_eq!(budget.total_charged(), 60);

    let err = budget.try_charge(t0, 50).expect_err("over limit");
    assert_eq!(
        err,
        FuelRateRefusal {
            limit_per_second: 100,
            charged_in_window: 60,
            requested_fuel: 50,
        }
    );
    assert_eq!(budget.charged_in_window(), 60);
    assert_eq!(budget.refusal_count(), 1);
}

#[test]
fn fuel_rate_budget_rolls_over_after_full_window() {
    let mut budget = AccountQuotas::default().fuel_budget();
    let limit = budget.limit_per_second();
    let t0 = Instant::now();

    assert!(budget.try_charge(t0, limit).is_ok());
    assert!(budget.try_charge(t0 + Duration::from_millis(500), 1).is_err());

    let t1 = t0 + FUEL_RATE_WINDOW;
    assert!(budget.try_charge(t1, 10).is_ok());
    assert_eq!(budget.charged_in_window(), 10);
    assert_eq!(budget.total_charged(), limit + 10);
}
