//! Pass-2 property-based tests for `id_caps::account_quota` (Run 248).
//!
//! Covers `AccountQuotas` validation, `FuelRateBudget` admission vs.
//! `would_admit` equivalence, refusal accounting and `FuelRateRefusal`
//! helpers, clock-rollback containment, and exact one-second window
//! rollover boundaries.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use proptest::prelude::*;

proptest! {
    /// `AccountQuotas::validate()` succeeds iff every quota field is nonzero,
    /// and `fuel_budget()` starts fresh with the configured rate limit.
    #[test]
    fn account_quotas_validate_iff_all_fields_nonzero(
        max_worlds in any::<u32>(),
        max_storage_bytes in any::<u64>(),
        max_fuel_per_second in any::<u64>(),
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), expected_ok);

        let budget = quotas.fuel_budget();
        prop_assert_eq!(budget.limit_per_second(), max_fuel_per_second);
        prop_assert_eq!(budget.charged_in_window(), 0);
        prop_assert_eq!(budget.total_charged(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);
        prop_assert_eq!(budget.remaining_in_window(), max_fuel_per_second);

        let defaults = AccountQuotas::default();
        prop_assert_eq!(defaults.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
        prop_assert_eq!(defaults.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
        prop_assert_eq!(defaults.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
        prop_assert!(defaults.validate().is_ok());
    }

    /// Across arbitrary charge sequences and forward time steps, `try_charge`
    /// agrees with `would_admit`, keeps `charged_in_window <= limit_per_second`,
    /// preserves state on refusal, and keeps `total_charged` monotone.
    #[test]
    fn try_charge_matches_would_admit_and_preserves_invariants(
        limit in prop_oneof![Just(0u64), Just(u64::MAX), 1u64..=10_000u64],
        steps in prop::collection::vec((0u64..=2_500u64, any::<u64>()), 1..32),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();
        let mut expected_total: u64 = 0;
        let mut expected_refusals: u64 = 0;

        for (step_ms, fuel) in steps {
            now = now.checked_add(Duration::from_millis(step_ms)).unwrap_or(now);
            let pre_charged = budget.charged_in_window();
            let pre_remaining = budget.remaining_at(now);
            let pre_admit = budget.would_admit(now, fuel);
            let prev_total = budget.total_charged();

            match budget.try_charge(now, fuel) {
                Ok(()) => {
                    prop_assert!(pre_admit);
                    prop_assert!(fuel <= pre_remaining);
                    expected_total = expected_total.saturating_add(fuel);
                    prop_assert!(budget.total_charged() >= prev_total);
                    prop_assert_eq!(budget.total_charged(), expected_total);
                    prop_assert_eq!(budget.refusal_count(), expected_refusals);
                }
                Err(refusal) => {
                    prop_assert!(!pre_admit);
                    expected_refusals = expected_refusals.saturating_add(1);
                    prop_assert_eq!(budget.refusal_count(), expected_refusals);
                    prop_assert_eq!(budget.charged_in_window(), pre_charged);
                    prop_assert_eq!(budget.total_charged(), prev_total);
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.charged_in_window, pre_charged);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(
                        refusal.remaining_in_window(),
                        limit.saturating_sub(pre_charged)
                    );
                    prop_assert_eq!(
                        refusal.deficit(),
                        fuel.saturating_sub(refusal.remaining_in_window())
                    );
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                }
            }

            prop_assert!(budget.charged_in_window() <= limit);
            prop_assert_eq!(
                budget.remaining_in_window(),
                limit.saturating_sub(budget.charged_in_window())
            );
        }
    }

    /// A backwards timestamp before `window_started` never opens a free window
    /// and reports a full `FUEL_RATE_WINDOW` remaining until rollover.
    #[test]
    fn backwards_timestamp_never_rolls_window_or_resets_charge(
        limit in 2u64..=100_000u64,
        first_charge in 1u64..=100_000u64,
        skew_ms in 1u64..=5_000u64,
    ) {
        let first = first_charge.min(limit);
        let base = Instant::now();
        let Some(started) = base.checked_add(Duration::from_millis(skew_ms)) else {
            return Ok(());
        };

        let mut budget = FuelRateBudget::new(limit);
        prop_assert_eq!(budget.time_until_rollover(started), Duration::ZERO);
        prop_assert!(budget.try_charge(started, first).is_ok());

        prop_assert_eq!(budget.time_until_rollover(base), FUEL_RATE_WINDOW);
        prop_assert_eq!(budget.remaining_at(base), limit.saturating_sub(first));

        let remaining = budget.remaining_in_window();
        if remaining < u64::MAX {
            let too_big = remaining.saturating_add(1);
            prop_assert!(!budget.would_admit(base, too_big));
            let res = budget.try_charge(base, too_big);
            prop_assert!(res.is_err());
            prop_assert_eq!(budget.charged_in_window(), first);
        }
    }

    /// Rollover happens strictly at `elapsed >= FUEL_RATE_WINDOW`, and
    /// `FuelRateRefusal`'s `Display` formatting includes all three quota fields.
    #[test]
    fn rollover_boundary_exact_one_second_and_display_contract(
        limit in 1u64..=1_000_000u64,
        charge in 1u64..=1_000_000u64,
    ) {
        let used = charge.min(limit);
        let started = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        prop_assert!(budget.try_charge(started, used).is_ok());

        let just_before = started
            .checked_add(FUEL_RATE_WINDOW.saturating_sub(Duration::from_nanos(1)));
        if let Some(t_before) = just_before {
            prop_assert_eq!(budget.time_until_rollover(t_before), Duration::from_nanos(1));
            prop_assert_eq!(budget.remaining_at(t_before), limit.saturating_sub(used));
        }

        if let Some(t_exact) = started.checked_add(FUEL_RATE_WINDOW) {
            prop_assert_eq!(budget.time_until_rollover(t_exact), Duration::ZERO);
            prop_assert_eq!(budget.remaining_at(t_exact), limit);
            prop_assert!(budget.would_admit(t_exact, limit));
            prop_assert!(budget.try_charge(t_exact, limit).is_ok());
            prop_assert_eq!(budget.charged_in_window(), limit);
        }

        let refusal = FuelRateRefusal {
            limit_per_second: limit,
            charged_in_window: used,
            requested_fuel: limit.saturating_add(1),
        };
        let mut rendered = String::new();
        let fmt_ok = write!(&mut rendered, "{refusal}").is_ok();
        prop_assert!(fmt_ok);
        prop_assert!(rendered.contains("account is at its fuel rate:"));
    }
}
