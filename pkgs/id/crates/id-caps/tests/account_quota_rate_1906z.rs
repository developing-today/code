#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget,
};

#[test]
fn account_quotas_validate_defaults_and_reject_zero_bounds() {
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
    defaults.validate().unwrap();

    assert!(
        AccountQuotas {
            max_worlds: 0,
            ..defaults
        }
        .validate()
        .is_err()
    );
    assert!(
        AccountQuotas {
            max_storage_bytes: 0,
            ..defaults
        }
        .validate()
        .is_err()
    );
    assert!(
        AccountQuotas {
            max_fuel_per_second: 0,
            ..defaults
        }
        .validate()
        .is_err()
    );
}

#[test]
fn fuel_rate_budget_enforces_window_refusal_and_rollover() {
    let mut budget = FuelRateBudget::new(1_000);
    let t0 = Instant::now();

    assert_eq!(budget.limit_per_second(), 1_000);
    assert_eq!(budget.remaining_at(t0), 1_000);
    assert!(budget.would_admit(t0, 600));
    assert_eq!(budget.time_until_rollover(t0), Duration::ZERO);

    budget.try_charge(t0, 600).unwrap();
    assert_eq!(budget.charged_in_window(), 600);
    assert_eq!(budget.remaining_in_window(), 400);
    assert_eq!(budget.total_charged(), 600);
    assert_eq!(budget.refusal_count(), 0);

    // A charge exceeding remaining allowance is refused whole without mutating charged_in_window.
    let t_mid = t0 + Duration::from_millis(250);
    assert!(!budget.would_admit(t_mid, 500));
    let refusal = budget.try_charge(t_mid, 500).unwrap_err();
    assert_eq!(refusal.limit_per_second, 1_000);
    assert_eq!(refusal.charged_in_window, 600);
    assert_eq!(refusal.requested_fuel, 500);
    assert_eq!(refusal.remaining_in_window(), 400);
    assert_eq!(budget.charged_in_window(), 600);
    assert_eq!(budget.refusal_count(), 1);
    assert_eq!(
        budget.time_until_rollover(t_mid),
        Duration::from_millis(750)
    );

    // After FUEL_RATE_WINDOW elapses, the window rolls over and admits the charge.
    let t_next = t0 + FUEL_RATE_WINDOW;
    assert_eq!(budget.remaining_at(t_next), 1_000);
    assert!(budget.would_admit(t_next, 500));
    budget.try_charge(t_next, 500).unwrap();
    assert_eq!(budget.charged_in_window(), 500);
    assert_eq!(budget.total_charged(), 1_100);
    assert_eq!(budget.refusal_count(), 1);
}

#[test]
fn fuel_rate_budget_rejects_single_charge_above_limit_even_on_fresh_window() {
    let quotas = AccountQuotas {
        max_worlds: 4,
        max_storage_bytes: 1024,
        max_fuel_per_second: 250,
    };
    let mut budget = quotas.fuel_budget();
    let now = Instant::now();

    let err = budget.try_charge(now, 251).unwrap_err();
    assert_eq!(err.limit_per_second, 250);
    assert_eq!(err.requested_fuel, 251);
    assert_eq!(budget.total_charged(), 0);
    assert_eq!(budget.refusal_count(), 1);
}
