//! Property-based edge-case tests for `id_worlds::guest_burn` (#20785).

use std::collections::BTreeMap;
use std::sync::Arc;

use id_worlds::guest_burn::{
    GuestBurnBudget, GuestBurnKeySnapshot, GuestBurnSnapshot, default_max_concurrent,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

proptest! {
    #[test]
    fn budget_bound_clamping_and_toggle(
        max_c in 0_usize..=64,
        per_acc in 0_usize..=64,
        updated_acc in prop::option::of(0_usize..=64),
    ) {
        prop_assert!(default_max_concurrent() >= 1);

        let budget = GuestBurnBudget::new(max_c);
        prop_assert_eq!(budget.max_concurrent(), max_c.max(1));
        prop_assert_eq!(budget.account_bound(), None);
        prop_assert_eq!(budget.waiting(), 0);

        let bounded = GuestBurnBudget::new_with_account_bound(max_c, per_acc);
        prop_assert_eq!(bounded.max_concurrent(), max_c.max(1));
        prop_assert_eq!(bounded.account_bound(), Some(per_acc.max(1)));

        bounded.set_account_bound(updated_acc);
        prop_assert_eq!(
            bounded.account_bound(),
            updated_acc.map(|v| v.max(1))
        );
        let snap = bounded.snapshot();
        prop_assert_eq!(snap.max_concurrent, max_c.max(1));
        prop_assert_eq!(snap.max_concurrent_per_account, updated_acc.map(|v| v.max(1)));
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert_eq!(snap.in_flight_max, 0);
        prop_assert_eq!(snap.available_slots(), max_c.max(1));
        prop_assert!(!snap.is_saturated());
        prop_assert_eq!(snap.utilization_permille(), 0);
    }

    #[test]
    fn snapshot_metrics_and_overflow_saturation(
        max_concurrent in prop_oneof![
            Just(0_usize),
            Just(1_usize),
            Just(usize::MAX),
            0_usize..=10_000,
        ],
        in_flight in prop_oneof![
            Just(0_usize),
            Just(1_usize),
            Just(usize::MAX),
            0_usize..=10_000,
        ],
        key_entries in prop::collection::vec(
            (
                "[a-z]{1,6}",
                prop_oneof![Just(0_u64), Just(u64::MAX), 0_u64..=10_000],
                prop_oneof![Just(0_u64), Just(u64::MAX), 0_u64..=10_000],
                prop_oneof![Just(0_u64), Just(u64::MAX), 0_u64..=10_000],
                prop_oneof![Just(0_u64), Just(u64::MAX), 0_u64..=10_000],
                any::<bool>(),
            ),
            0..=6
        ),
    ) {
        let mut keys = BTreeMap::new();
        for (name, admitted, waits, settled_fuel, yields, long_call) in key_entries {
            keys.insert(
                name,
                GuestBurnKeySnapshot {
                    in_flight: 0,
                    admitted,
                    waits,
                    settled_fuel,
                    yields,
                    turn_checks: 0,
                    max_turn_fuel_spent: 0,
                    long_call,
                },
            );
        }

        let snap = GuestBurnSnapshot {
            max_concurrent,
            max_concurrent_per_account: None,
            in_flight,
            in_flight_max: in_flight,
            keys: keys.clone(),
            accounts: BTreeMap::new(),
        };

        prop_assert_eq!(snap.is_saturated(), in_flight >= max_concurrent);
        prop_assert_eq!(snap.available_slots(), max_concurrent.saturating_sub(in_flight));

        let permille = snap.utilization_permille();
        prop_assert!(permille <= 1_000);
        if max_concurrent == 0 {
            prop_assert_eq!(permille, 0);
        } else if in_flight >= max_concurrent {
            prop_assert_eq!(permille, 1_000);
        }

        let expected_admitted = keys
            .values()
            .fold(0_u64, |acc, k| acc.saturating_add(k.admitted));
        let expected_waits = keys
            .values()
            .fold(0_u64, |acc, k| acc.saturating_add(k.waits));
        let expected_fuel = keys
            .values()
            .fold(0_u64, |acc, k| acc.saturating_add(k.settled_fuel));
        let expected_yields = keys
            .values()
            .fold(0_u64, |acc, k| acc.saturating_add(k.yields));
        let expected_long = keys.values().filter(|k| k.long_call).count();

        prop_assert_eq!(snap.total_admitted(), expected_admitted);
        prop_assert_eq!(snap.total_waits(), expected_waits);
        prop_assert_eq!(snap.total_settled_fuel(), expected_fuel);
        prop_assert_eq!(snap.total_yields(), expected_yields);
        prop_assert_eq!(snap.long_call_key_count(), expected_long);
    }

    #[test]
    fn permit_yield_and_settle_accounting_never_double_charges(
        yield_spends in prop::collection::vec(0_u64..=10_000_000, 0..=8),
        final_spend in 0_u64..=10_000_000,
        allowance in 0_u64..=10_000_000,
        explicit_settle in any::<bool>(),
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit = budget.acquire("world-a", allowance);

        let mut expected_charged = 0_u64;
        for &spend in &yield_spends {
            let yielded = permit.yield_turn(spend);
            // No competing waiter exists, so yield_turn is work-conserving.
            prop_assert!(!yielded);
            expected_charged = expected_charged.max(spend);
        }

        let terminal_fuel = if explicit_settle {
            permit.settle(final_spend);
            final_spend
        } else {
            drop(permit);
            allowance
        };
        let expected_total = expected_charged.max(terminal_fuel);

        let snap = budget.snapshot();
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert_eq!(snap.in_flight_max, 1);
        prop_assert_eq!(budget.waiting(), 0);

        let key_snap = snap
            .keys
            .get("world-a")
            .ok_or_else(|| TestCaseError::fail("missing key snapshot"))?;
        let acct_snap = snap
            .accounts
            .get("world-a")
            .ok_or_else(|| TestCaseError::fail("missing account snapshot"))?;
        prop_assert_eq!(key_snap.in_flight, 0);
        prop_assert_eq!(key_snap.admitted, 1);
        prop_assert_eq!(key_snap.waits, 0);
        prop_assert_eq!(key_snap.yields, 0);
        prop_assert_eq!(key_snap.settled_fuel, expected_total);
        prop_assert_eq!(acct_snap.settled_fuel, expected_total);
    }

    #[test]
    fn permit_epoch_and_adaptive_turn_checks_and_classification(
        observed_spends in prop::collection::vec(0_u64..=5_000_000, 1..=5),
        turn_fuel in 1_u64..=100_000,
        warmup_fuel in 1_u64..=100_000,
        final_spend in 0_u64..=5_000_000,
        use_epoch in any::<bool>(),
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit = budget.acquire_charged_with_classification(
            "world-k",
            "acct-a",
            final_spend,
            true,
        );

        let mut expected_checks = 0_u64;
        let mut expected_max_turn = 0_u64;
        let mut charged = 0_u64;

        for &obs in &observed_spends {
            expected_checks = expected_checks.saturating_add(1);
            let delta = obs.saturating_sub(charged);
            expected_max_turn = expected_max_turn.max(delta);
            if use_epoch {
                let yielded = permit.yield_turn_at_epoch(obs);
                prop_assert!(!yielded);
            } else {
                let yielded = permit.yield_turn_adaptively(obs, turn_fuel, warmup_fuel);
                prop_assert!(!yielded);
                if delta >= turn_fuel {
                    charged = charged.max(obs);
                }
            }
        }
        permit.settle(final_spend);

        let snap = budget.snapshot();
        let key_snap = snap
            .keys
            .get("world-k")
            .ok_or_else(|| TestCaseError::fail("missing world-k snapshot"))?;
        prop_assert_eq!(key_snap.turn_checks, expected_checks);
        prop_assert_eq!(key_snap.max_turn_fuel_spent, expected_max_turn);
        let expected_long = use_epoch || final_spend >= 3_000_000;
        prop_assert_eq!(key_snap.long_call, expected_long);
        prop_assert_eq!(snap.long_call_key_count(), usize::from(expected_long));
    }

    #[test]
    fn acquire_charged_aggregates_distinct_keys_under_shared_account(
        f1 in 0_u64..=1_000_000,
        f2 in 0_u64..=1_000_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new_with_account_bound(4, 2));
        let p1 = budget.acquire_charged("world-1", "shared-acct", f1);
        let p2 = budget.acquire_charged("world-2", "shared-acct", f2);

        let mid = budget.snapshot();
        prop_assert_eq!(mid.in_flight, 2);
        prop_assert_eq!(mid.in_flight_max, 2);
        prop_assert_eq!(mid.available_slots(), 2);
        prop_assert_eq!(mid.utilization_permille(), 500);

        p1.settle(f1);
        p2.settle(f2);

        let done = budget.snapshot();
        prop_assert_eq!(done.in_flight, 0);
        prop_assert_eq!(done.in_flight_max, 2);
        prop_assert_eq!(done.total_admitted(), 2);
        prop_assert_eq!(done.total_settled_fuel(), f1.saturating_add(f2));

        let acct = done
            .accounts
            .get("shared-acct")
            .ok_or_else(|| TestCaseError::fail("missing shared-acct snapshot"))?;
        prop_assert_eq!(acct.admitted, 2);
        prop_assert_eq!(acct.settled_fuel, f1.saturating_add(f2));
        prop_assert_eq!(acct.in_flight, 0);
    }
}
