#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget,
};

#[test]
fn account_quotas_defaults_and_validation() {
    let quotas = AccountQuotas::default();
    assert_eq!(quotas.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
    assert_eq!(quotas.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
    assert_eq!(
        quotas.max_fuel_per_second,
        DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
    );
    quotas.validate().unwrap();

    let bad = AccountQuotas {
        max_worlds: 0,
        ..quotas
    };
    assert!(bad.validate().is_err());
}

#[test]
fn fuel_rate_budget_enforces_window_and_resets_after_interval() {
    let mut budget = FuelRateBudget::new(1_000);
    let t0 = Instant::now();
    budget.try_charge(t0, 600).unwrap();
    budget.try_charge(t0, 400).unwrap();
    assert_eq!(budget.charged_in_window(), 1_000);
    assert_eq!(budget.total_charged(), 1_000);

    let err = budget.try_charge(t0, 1).unwrap_err();
    assert_eq!(err.limit_per_second, 1_000);
    assert_eq!(budget.refusal_count(), 1);

    let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(10);
    budget.try_charge(t1, 500).unwrap();
    assert_eq!(budget.charged_in_window(), 500);
    assert_eq!(budget.total_charged(), 1_500);
}
