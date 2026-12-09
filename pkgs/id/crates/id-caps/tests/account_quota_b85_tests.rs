#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget,
};

#[test]
fn default_account_quotas_validate_and_match_constants() {
    let q = AccountQuotas::default();
    assert_eq!(q.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
    assert_eq!(q.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
    assert_eq!(q.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
    assert!(q.validate().is_ok());

    let budget = q.fuel_budget();
    assert_eq!(budget.limit_per_second(), DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
}

#[test]
fn fuel_rate_budget_enforces_limit_and_counts_refusals() {
    let mut budget = FuelRateBudget::new(100);
    let t0 = Instant::now();
    assert!(budget.try_charge(t0, 60).is_ok());
    assert_eq!(budget.charged_in_window(), 60);
    assert_eq!(budget.total_charged(), 60);

    let refusal = budget.try_charge(t0, 50).unwrap_err();
    assert_eq!(refusal.limit_per_second, 100);
    assert_eq!(refusal.charged_in_window, 60);
    assert_eq!(refusal.requested_fuel, 50);
    assert_eq!(budget.refusal_count(), 1);
}

#[test]
fn fuel_rate_budget_resets_after_window_elapses() {
    let mut budget = FuelRateBudget::new(100);
    let t0 = Instant::now();
    budget.try_charge(t0, 100).unwrap();

    let t1 = t0 + FUEL_RATE_WINDOW;
    assert!(budget.try_charge(t1, 40).is_ok());
    assert_eq!(budget.charged_in_window(), 40);
    assert_eq!(budget.total_charged(), 140);
}
