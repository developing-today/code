//! Integration tests for per-account quota validation and deterministic
//! fixed-window fuel-rate accounting (#1067, F12.10).

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};

#[test]
fn account_quotas_defaults_validate_and_spawn_matching_budget() {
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

    let budget = defaults.fuel_budget();
    assert_eq!(budget.limit_per_second(), defaults.max_fuel_per_second);
    assert_eq!(budget.charged_in_window(), 0);
    assert_eq!(budget.total_charged(), 0);
    assert_eq!(budget.refusal_count(), 0);
    assert_eq!(budget.remaining_in_window(), defaults.max_fuel_per_second);
}

#[test]
fn preflight_helpers_and_refusal_arithmetic_leave_state_unmutated() {
    let mut budget = FuelRateBudget::new(1_000);
    let t0 = Instant::now();

    assert_eq!(budget.remaining_at(t0), 1_000);
    assert!(budget.would_admit(t0, 1_000));
    assert!(!budget.would_admit(t0, 1_001));
    assert_eq!(budget.time_until_rollover(t0), Duration::ZERO);

    assert!(budget.try_charge(t0, 600).is_ok());
    assert_eq!(budget.charged_in_window(), 600);
    assert_eq!(budget.remaining_in_window(), 400);

    let t_mid = t0 + Duration::from_millis(250);
    assert_eq!(budget.remaining_at(t_mid), 400);
    assert!(budget.would_admit(t_mid, 400));
    assert!(!budget.would_admit(t_mid, 401));
    assert_eq!(
        budget.time_until_rollover(t_mid),
        FUEL_RATE_WINDOW - Duration::from_millis(250)
    );

    // Refused charge must not mutate charged_in_window or total_charged,
    // and must report exact remaining, deficit, and exceeds_limit_alone.
    let refusal = budget.try_charge(t_mid, 550);
    assert_eq!(
        refusal,
        Err(FuelRateRefusal {
            limit_per_second: 1_000,
            charged_in_window: 600,
            requested_fuel: 550,
        })
    );
    if let Err(err) = refusal {
        assert_eq!(err.remaining_in_window(), 400);
        assert_eq!(err.deficit(), 150);
        assert!(!err.exceeds_limit_alone());
    }
    assert_eq!(budget.charged_in_window(), 600);
    assert_eq!(budget.total_charged(), 600);
    assert_eq!(budget.refusal_count(), 1);

    // A single charge exceeding the whole per-second limit flags exceeds_limit_alone.
    let huge = budget.try_charge(t_mid, 1_500);
    assert!(matches!(huge, Err(err) if err.exceeds_limit_alone() && err.deficit() == 1_100));
    assert_eq!(budget.refusal_count(), 2);
}

#[test]
fn window_rollover_and_backwards_clock_step_preserve_fairness() {
    let mut budget = FuelRateBudget::new(500);
    let t0 = Instant::now();
    let t_later = t0 + Duration::from_millis(400);

    assert!(budget.try_charge(t_later, 350).is_ok());
    // Backwards clock step (t0 < t_later) must stay inside the active window.
    assert_eq!(budget.time_until_rollover(t0), FUEL_RATE_WINDOW);
    assert_eq!(budget.remaining_at(t0), 150);
    assert!(budget.try_charge(t0, 200).is_err());
    assert_eq!(budget.refusal_count(), 1);

    // Exactly one full window after t_later opens a fresh window.
    let t_next = t_later + FUEL_RATE_WINDOW;
    assert_eq!(budget.remaining_at(t_next), 500);
    assert_eq!(budget.time_until_rollover(t_next), Duration::ZERO);
    assert!(budget.try_charge(t_next, 500).is_ok());
    assert_eq!(budget.charged_in_window(), 500);
    assert_eq!(budget.total_charged(), 850);
    assert_eq!(budget.refusal_count(), 1);
}
