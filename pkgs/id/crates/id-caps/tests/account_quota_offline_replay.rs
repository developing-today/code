//! Defensive offline-replay verification tests for `id_caps::account_quota`.
//!
//! Covers `AccountQuotas` default constants and zero-field validation, exact
//! `FUEL_RATE_WINDOW` rollover boundaries, atomic refusal accounting and
//! `FuelRateRefusal` arithmetic (`remaining_in_window`, `deficit`,
//! `exceeds_limit_alone`), `u64::MAX` checked-addition overflow protection,
//! backwards clock-step resilience without panic or spurious rollover, and
//! zero-limit / zero-fuel edge cases.
//!
//! Refs #1067.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};

#[test]
fn account_quotas_defaults_and_zero_field_validation() {
    assert_eq!(DEFAULT_ACCOUNT_MAX_WORLDS, 16);
    assert_eq!(DEFAULT_ACCOUNT_MAX_STORAGE_BYTES, 1024 * 1024 * 1024);
    assert_eq!(DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, 100_000_000);
    assert_eq!(FUEL_RATE_WINDOW, Duration::from_secs(1));

    let defaults = AccountQuotas::default();
    assert!(defaults.validate().is_ok());
    assert_eq!(
        defaults.fuel_budget().limit_per_second(),
        DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND
    );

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
fn exact_window_rollover_boundary_and_remaining_queries() {
    let t0 = Instant::now();
    let mut budget = FuelRateBudget::new(1_000);

    // Before first charge, no window is open.
    assert_eq!(budget.time_until_rollover(t0), Duration::ZERO);
    assert_eq!(budget.remaining_at(t0), 1_000);
    assert!(budget.would_admit(t0, 1_000));
    assert!(!budget.would_admit(t0, 1_001));

    budget.try_charge(t0, 600).expect("initial charge");
    assert_eq!(budget.charged_in_window(), 600);
    assert_eq!(budget.remaining_in_window(), 400);
    assert_eq!(budget.total_charged(), 600);

    // 1 ns before rollover: still in the same window.
    let just_before = t0 + FUEL_RATE_WINDOW - Duration::from_nanos(1);
    assert_eq!(budget.remaining_at(just_before), 400);
    assert!(budget.would_admit(just_before, 400));
    assert!(!budget.would_admit(just_before, 401));
    assert_eq!(
        budget.time_until_rollover(just_before),
        Duration::from_nanos(1)
    );

    // Exactly at rollover (`elapsed == FUEL_RATE_WINDOW`): fresh window capacity.
    let at_rollover = t0 + FUEL_RATE_WINDOW;
    assert_eq!(budget.remaining_at(at_rollover), 1_000);
    assert!(budget.would_admit(at_rollover, 1_000));
    assert_eq!(budget.time_until_rollover(at_rollover), Duration::ZERO);

    budget
        .try_charge(at_rollover, 700)
        .expect("charge after rollover");
    assert_eq!(budget.charged_in_window(), 700);
    assert_eq!(budget.remaining_in_window(), 300);
    assert_eq!(budget.total_charged(), 1_300);
}

#[test]
fn refused_charge_preserves_accounting_and_reports_exact_refusal_math() {
    let t0 = Instant::now();
    let mut budget = FuelRateBudget::new(500);
    budget.try_charge(t0, 350).expect("first charge");

    let err = budget.try_charge(t0, 200).expect_err("must refuse overage");
    assert_eq!(
        err,
        FuelRateRefusal {
            limit_per_second: 500,
            charged_in_window: 350,
            requested_fuel: 200,
        }
    );
    assert_eq!(err.remaining_in_window(), 150);
    assert_eq!(err.deficit(), 50);
    assert!(!err.exceeds_limit_alone());

    // Accounting must be unchanged except refusal_count.
    assert_eq!(budget.charged_in_window(), 350);
    assert_eq!(budget.total_charged(), 350);
    assert_eq!(budget.refusal_count(), 1);

    // Remaining exact capacity can still be charged cleanly.
    budget.try_charge(t0, 150).expect("exact remaining fits");
    assert_eq!(budget.charged_in_window(), 500);
    assert_eq!(budget.total_charged(), 500);
    assert_eq!(budget.remaining_in_window(), 0);
}

#[test]
fn single_charge_exceeding_limit_and_u64_max_overflow_refuse_without_panic() {
    let t0 = Instant::now();
    let mut budget = FuelRateBudget::new(1_000);
    budget.try_charge(t0, 1).expect("seed 1 fuel");

    let overflow_err = budget
        .try_charge(t0, u64::MAX)
        .expect_err("u64::MAX must refuse via checked_add");
    assert!(overflow_err.exceeds_limit_alone());
    assert_eq!(overflow_err.remaining_in_window(), 999);
    assert_eq!(overflow_err.deficit(), u64::MAX - 999);
    assert_eq!(budget.charged_in_window(), 1);
    assert_eq!(budget.total_charged(), 1);
    assert_eq!(budget.refusal_count(), 1);

    let mut fresh = FuelRateBudget::new(100);
    let too_big = fresh
        .try_charge(t0, 101)
        .expect_err("charge above limit must refuse even in fresh window");
    assert!(too_big.exceeds_limit_alone());
    assert_eq!(too_big.remaining_in_window(), 100);
    assert_eq!(too_big.deficit(), 1);
    assert_eq!(fresh.total_charged(), 0);
    assert_eq!(fresh.refusal_count(), 1);
}

#[test]
fn backwards_clock_step_stays_in_active_window_without_panic_or_rollover() {
    let earlier = Instant::now();
    let later = earlier + Duration::from_millis(500);

    let mut budget = FuelRateBudget::new(500);
    budget.try_charge(later, 400).expect("open window at later");

    // Stepping backwards (`earlier < later`) must stay in the active window.
    assert_eq!(budget.remaining_at(earlier), 100);
    assert_eq!(budget.time_until_rollover(earlier), FUEL_RATE_WINDOW);
    assert!(budget.would_admit(earlier, 100));
    assert!(!budget.would_admit(earlier, 101));

    let err = budget
        .try_charge(earlier, 150)
        .expect_err("backwards timestamp must not roll window");
    assert_eq!(err.remaining_in_window(), 100);
    assert_eq!(err.deficit(), 50);

    budget
        .try_charge(earlier, 100)
        .expect("remaining 100 fits inside active window");
    assert_eq!(budget.charged_in_window(), 500);
    assert_eq!(budget.total_charged(), 500);
}

#[test]
fn zero_limit_budget_admits_only_zero_fuel_charges() {
    let t0 = Instant::now();
    let mut budget = FuelRateBudget::new(0);

    budget
        .try_charge(t0, 0)
        .expect("zero-fuel charge always fits");
    assert_eq!(budget.charged_in_window(), 0);
    assert_eq!(budget.total_charged(), 0);

    let err = budget
        .try_charge(t0, 1)
        .expect_err("nonzero charge on zero-limit budget must refuse");
    assert!(err.exceeds_limit_alone());
    assert_eq!(err.remaining_in_window(), 0);
    assert_eq!(err.deficit(), 1);
    assert_eq!(budget.refusal_count(), 1);
}
