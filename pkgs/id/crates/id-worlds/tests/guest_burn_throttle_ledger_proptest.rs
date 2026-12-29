//! Property-based integration tests for `id_worlds::guest_burn`.
//!
//! Covers concurrency-bound clamping, per-account bound updates, snapshot
//! accounting invariants (`is_saturated`, `available_slots`,
//! `utilization_permille`, totals), cooperative turn yields without double
//! charging, adaptive short-call warm-up vs. long-call reclassification, and
//! unsettled drop-fallback settlement.

use std::sync::Arc;

use id_worlds::guest_burn::{GuestBurnBudget, default_max_concurrent};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `GuestBurnBudget::new` and `new_with_account_bound` clamp zero bounds
    /// to at least one so callers can never deadlock on a zero-slot pool, and
    /// `set_account_bound` reflects updates and `None` clearing accurately.
    #[test]
    fn prop_budget_bounds_clamp_zero_to_one_and_track_updates(
        raw_max in 0_usize..=64,
        raw_per_account in 0_usize..=64,
        updated_bound in proptest::option::of(0_usize..=64),
    ) {
        let budget = GuestBurnBudget::new(raw_max);
        prop_assert_eq!(budget.max_concurrent(), raw_max.max(1));
        prop_assert_eq!(budget.account_bound(), None);
        prop_assert_eq!(budget.waiting(), 0);
        prop_assert!(default_max_concurrent() >= 1);

        let bounded = GuestBurnBudget::new_with_account_bound(raw_max, raw_per_account);
        prop_assert_eq!(bounded.max_concurrent(), raw_max.max(1));
        prop_assert_eq!(bounded.account_bound(), Some(raw_per_account.max(1)));

        bounded.set_account_bound(updated_bound);
        prop_assert_eq!(
            bounded.account_bound(),
            updated_bound.map(|b| b.max(1)),
        );

        let snap = bounded.snapshot();
        prop_assert_eq!(snap.max_concurrent, raw_max.max(1));
        prop_assert_eq!(snap.max_concurrent_per_account, updated_bound.map(|b| b.max(1)));
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert_eq!(snap.available_slots(), snap.max_concurrent);
        prop_assert!(!snap.is_saturated());
        prop_assert_eq!(snap.utilization_permille(), 0);
    }

    /// Holding `hold_count` permits simultaneously within a budget of capacity
    /// `cap` keeps `in_flight`, `in_flight_max`, `available_slots`,
    /// `is_saturated`, `utilization_permille`, and `total_admitted` consistent,
    /// and releasing all permits restores `in_flight == 0`.
    #[test]
    fn prop_snapshot_slot_invariants_across_active_permits(
        cap in 1_usize..=16,
        hold_ratio in 0_usize..=16,
        allowance in 0_u64..=50_000,
    ) {
        let hold_count = hold_ratio % (cap + 1);
        let budget = Arc::new(GuestBurnBudget::new(cap));
        let mut permits = Vec::with_capacity(hold_count);

        for idx in 0..hold_count {
            let key = format!("key-{idx}");
            let account = format!("acct-{}", idx % 3);
            permits.push(budget.acquire_charged(&key, &account, allowance));
        }

        let snap = budget.snapshot();
        prop_assert_eq!(snap.max_concurrent, cap);
        prop_assert_eq!(snap.in_flight, hold_count);
        prop_assert_eq!(snap.in_flight_max, hold_count);
        prop_assert_eq!(snap.available_slots(), cap.saturating_sub(hold_count));
        prop_assert_eq!(snap.is_saturated(), hold_count >= cap);
        prop_assert_eq!(snap.total_admitted(), u64::try_from(hold_count).unwrap_or(u64::MAX));
        prop_assert_eq!(snap.total_waits(), 0);
        prop_assert!(snap.utilization_permille() <= 1_000);
        if hold_count == 0 {
            prop_assert_eq!(snap.utilization_permille(), 0);
        } else if hold_count == cap {
            prop_assert_eq!(snap.utilization_permille(), 1_000);
        }

        for permit in permits {
            permit.settle(allowance / 2);
        }

        let after = budget.snapshot();
        prop_assert_eq!(after.in_flight, 0);
        prop_assert_eq!(after.in_flight_max, hold_count);
        prop_assert_eq!(after.available_slots(), cap);
        prop_assert!(!after.is_saturated());
        prop_assert_eq!(after.utilization_permille(), 0);
    }

    /// Monotonic cumulative `yield_turn` calls followed by `settle` charge the
    /// exact final fuel spend once without double-counting intermediate turn
    /// charges, and keep key and account `settled_fuel` identical.
    #[test]
    fn prop_yield_turn_and_settle_do_not_double_charge_fuel(
        deltas in prop::collection::vec(0_u64..=10_000, 1..=8),
        final_delta in 0_u64..=10_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit = budget.acquire_charged("guest-a", "acct-a", 1_000_000);
        let mut cumulative = 0_u64;

        for delta in &deltas {
            cumulative = cumulative.saturating_add(*delta);
            let yielded = permit.yield_turn(cumulative);
            // With no competing waiters, the call keeps its permit immediately.
            prop_assert!(!yielded);
        }

        let total_spent = cumulative.saturating_add(final_delta);
        permit.settle(total_spent);

        let snap = budget.snapshot();
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert_eq!(snap.total_settled_fuel(), total_spent);
        prop_assert_eq!(snap.total_yields(), 0);
        let Some(key_snap) = snap.keys.get("guest-a") else {
            return Err(TestCaseError::fail("expected guest-a key snapshot"));
        };
        let Some(acct_snap) = snap.accounts.get("acct-a") else {
            return Err(TestCaseError::fail("expected acct-a account snapshot"));
        };
        prop_assert_eq!(key_snap.settled_fuel, total_spent);
        prop_assert_eq!(acct_snap.settled_fuel, total_spent);
        prop_assert_eq!(key_snap.admitted, 1);
        prop_assert_eq!(acct_snap.admitted, 1);
    }

    /// Dropping an unsettled `GuestBurnPermit` charges the remaining full
    /// `fuel_allowance` (minus any fuel already settled via `yield_turn`) and
    /// releases the concurrency slot.
    #[test]
    fn prop_unsettled_drop_charges_remaining_allowance(
        allowance in 0_u64..=100_000,
        partial_spend in 0_u64..=100_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        {
            let mut permit = budget.acquire("drop-key", allowance);
            let _ = permit.yield_turn(partial_spend);
            // Intentionally drop without calling `settle`.
        }

        let expected = partial_spend.max(allowance);
        let snap = budget.snapshot();
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert_eq!(snap.total_settled_fuel(), expected);
        let Some(key_snap) = snap.keys.get("drop-key") else {
            return Err(TestCaseError::fail("expected drop-key snapshot"));
        };
        prop_assert_eq!(key_snap.in_flight, 0);
        prop_assert_eq!(key_snap.settled_fuel, expected);
    }

    /// `yield_turn_at_epoch` records `turn_checks`, tracks the peak observed
    /// turn fuel in `max_turn_fuel_spent`, and classifies the key as long-call
    /// when classification is enabled.
    #[test]
    fn prop_epoch_yield_records_turn_checks_and_long_classification(
        observations in prop::collection::vec(0_u64..=50_000, 1..=6),
        classify_call in any::<bool>(),
        final_fuel in 0_u64..=50_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit = budget.acquire_charged_with_classification(
            "epoch-key",
            "epoch-acct",
            100_000,
            classify_call,
        );
        let mut expected_max = 0_u64;
        for obs in &observations {
            expected_max = expected_max.max(*obs);
            let _ = permit.yield_turn_at_epoch(*obs);
        }
        permit.settle(final_fuel);

        let snap = budget.snapshot();
        let Some(key_snap) = snap.keys.get("epoch-key") else {
            return Err(TestCaseError::fail("expected epoch-key snapshot"));
        };
        prop_assert_eq!(
            key_snap.turn_checks,
            u64::try_from(observations.len()).unwrap_or(u64::MAX),
        );
        prop_assert_eq!(key_snap.max_turn_fuel_spent, expected_max);
        prop_assert_eq!(key_snap.settled_fuel, final_fuel);
        if classify_call {
            prop_assert!(key_snap.long_call);
            prop_assert_eq!(snap.long_call_key_count(), 1);
        } else {
            prop_assert!(!key_snap.long_call);
            prop_assert_eq!(snap.long_call_key_count(), 0);
        }
    }

    /// `yield_turn_adaptively` increments `turn_checks` on every call and only
    /// charges turn fuel once `fuel_spent - charged` reaches the applicable
    /// threshold, preserving exact final settled fuel.
    #[test]
    fn prop_adaptive_yield_tracks_checks_and_final_settlement(
        turn_fuel in 1_u64..=5_000,
        warmup_fuel in 1_u64..=10_000,
        step_one in 0_u64..=5_000,
        step_two in 0_u64..=15_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit = budget.acquire("adapt-key", 100_000);
        let _ = permit.yield_turn_adaptively(step_one, turn_fuel, warmup_fuel);
        let second = step_one.saturating_add(step_two);
        let _ = permit.yield_turn_adaptively(second, turn_fuel, warmup_fuel);
        permit.settle(second);

        let snap = budget.snapshot();
        let Some(key_snap) = snap.keys.get("adapt-key") else {
            return Err(TestCaseError::fail("expected adapt-key snapshot"));
        };
        prop_assert_eq!(key_snap.turn_checks, 2);
        prop_assert_eq!(key_snap.settled_fuel, second);
        prop_assert!(key_snap.max_turn_fuel_spent <= second);
    }
}
