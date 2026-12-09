#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget,
};

#[test]
fn default_account_quotas_validate_and_reject_zero_fields() {
    assert_eq!(DEFAULT_ACCOUNT_MAX_WORLDS, 16);
    assert_eq!(DEFAULT_ACCOUNT_MAX_STORAGE_BYTES, 1024 * 1024 * 1024);
    assert_eq!(DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, 100_000_000);
    assert_eq!(FUEL_RATE_WINDOW.as_secs(), 1);

    let defaults = AccountQuotas::default();
    defaults.validate().unwrap();

    let mut zero_worlds = defaults;
    zero_worlds.max_worlds = 0;
    assert!(zero_worlds.validate().is_err());

    let mut zero_storage = defaults;
    zero_storage.max_storage_bytes = 0;
    assert!(zero_storage.validate().is_err());

    let mut zero_fuel = defaults;
    zero_fuel.max_fuel_per_second = 0;
    assert!(zero_fuel.validate().is_err());
}

#[test]
fn fuel_rate_budget_tracks_charges_and_refuses_excess() {
    let mut budget = FuelRateBudget::new(1_000);
    assert_eq!(budget.limit_per_second(), 1_000);
    let now = Instant::now();

    budget.try_charge(now, 400).unwrap();
    budget.try_charge(now, 600).unwrap();
    assert_eq!(budget.charged_in_window(), 1_000);
    assert_eq!(budget.total_charged(), 1_000);
    assert_eq!(budget.refusal_count(), 0);

    assert!(budget.try_charge(now, 1).is_err());
    assert_eq!(budget.refusal_count(), 1);
}

#[test]
fn fuel_rate_budget_resets_after_window_elapses() {
    let quotas = AccountQuotas {
        max_worlds: 4,
        max_storage_bytes: 1_024,
        max_fuel_per_second: 500,
    };
    let mut budget = quotas.fuel_budget();
    let t0 = Instant::now();
    budget.try_charge(t0, 500).unwrap();
    let t1 = t0 + FUEL_RATE_WINDOW;
    budget.try_charge(t1, 250).unwrap();
    assert_eq!(budget.charged_in_window(), 250);
    assert_eq!(budget.total_charged(), 750);
}
