#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget,
};

#[test]
fn default_account_quotas_match_constants_and_validate() {
    let quotas = AccountQuotas::default();
    assert_eq!(quotas.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
    assert_eq!(quotas.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
    assert_eq!(quotas.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
    assert!(quotas.validate().is_ok());

    let budget = quotas.fuel_budget();
    assert_eq!(budget.limit_per_second(), DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
    assert_eq!(budget.charged_in_window(), 0);
    assert_eq!(budget.total_charged(), 0);
    assert_eq!(budget.refusal_count(), 0);
}

#[test]
fn account_quotas_reject_zero_fields() {
    let mut q = AccountQuotas::default();
    q.max_worlds = 0;
    assert!(q.validate().is_err());

    let mut q = AccountQuotas::default();
    q.max_storage_bytes = 0;
    assert!(q.validate().is_err());

    let mut q = AccountQuotas::default();
    q.max_fuel_per_second = 0;
    assert!(q.validate().is_err());
}

#[test]
fn fuel_rate_budget_enforces_window_limit_and_resets_after_window() {
    let mut budget = FuelRateBudget::new(100);
    let t0 = Instant::now();

    budget.try_charge(t0, 60).unwrap();
    budget.try_charge(t0, 40).unwrap();
    assert_eq!(budget.charged_in_window(), 100);
    assert_eq!(budget.total_charged(), 100);

    let refusal = budget.try_charge(t0, 1).unwrap_err();
    assert_eq!(refusal.limit_per_second, 100);
    assert_eq!(refusal.charged_in_window, 100);
    assert_eq!(refusal.requested_fuel, 1);
    assert!(!refusal.to_string().is_empty());
    assert_eq!(budget.refusal_count(), 1);

    let t1 = t0 + FUEL_RATE_WINDOW;
    budget.try_charge(t1, 50).unwrap();
    assert_eq!(budget.charged_in_window(), 50);
    assert_eq!(budget.total_charged(), 150);
}
