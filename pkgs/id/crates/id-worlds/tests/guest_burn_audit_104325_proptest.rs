//! Audit property-based and boundary tests for `id_worlds::guest_burn` (Refs #20785).

use std::collections::BTreeMap;
use std::sync::Arc;

use id_worlds::guest_burn::{GuestBurnBudget, GuestBurnKeySnapshot, GuestBurnSnapshot};
use proptest::prelude::*;

const SHORT_CALL_THRESHOLD: u64 = 3_000_000;

proptest! {
    #[test]
    fn snapshot_utilization_and_aggregate_totals_invariants(
        max_concurrent in 0usize..=128,
        in_flight in 0usize..=160,
        key_rows in prop::collection::btree_map(
            "[a-z0-9_-]{1,12}",
            (
                any::<u64>(),
                any::<u64>(),
                any::<u64>(),
                any::<u64>(),
                any::<bool>(),
            ),
            0..=12,
        ),
    ) {
        let mut keys = BTreeMap::new();
        let mut expected_admitted = 0_u64;
        let mut expected_waits = 0_u64;
        let mut expected_fuel = 0_u64;
        let mut expected_yields = 0_u64;
        let mut expected_long = 0_usize;

        for (name, (admitted, waits, settled_fuel, yields, long_call)) in key_rows {
            expected_admitted = expected_admitted.saturating_add(admitted);
            expected_waits = expected_waits.saturating_add(waits);
            expected_fuel = expected_fuel.saturating_add(settled_fuel);
            expected_yields = expected_yields.saturating_add(yields);
            if long_call {
                expected_long += 1;
            }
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
            keys,
            accounts: BTreeMap::new(),
        };

        prop_assert_eq!(snap.is_saturated(), in_flight >= max_concurrent);
        prop_assert_eq!(snap.available_slots(), max_concurrent.saturating_sub(in_flight));

        let util = snap.utilization_permille();
        if max_concurrent == 0 {
            prop_assert_eq!(util, 0);
        } else if in_flight >= max_concurrent {
            prop_assert_eq!(util, 1_000);
        } else {
            prop_assert!(util <= 1_000);
        }

        prop_assert_eq!(snap.total_admitted(), expected_admitted);
        prop_assert_eq!(snap.total_waits(), expected_waits);
        prop_assert_eq!(snap.total_settled_fuel(), expected_fuel);
        prop_assert_eq!(snap.total_yields(), expected_yields);
        prop_assert_eq!(snap.long_call_key_count(), expected_long);
    }

    #[test]
    fn budget_bound_clamping_and_set_account_bound_roundtrip(
        raw_global in 0usize..=64,
        raw_acct in 0usize..=64,
        updates in prop::collection::vec(prop::option::of(0usize..=64), 0..=16),
    ) {
        let plain = GuestBurnBudget::new(raw_global);
        prop_assert_eq!(plain.max_concurrent(), raw_global.max(1));
        prop_assert_eq!(plain.account_bound(), None);
        prop_assert_eq!(plain.waiting(), 0);

        let bounded = GuestBurnBudget::new_with_account_bound(raw_global, raw_acct);
        prop_assert_eq!(bounded.max_concurrent(), raw_global.max(1));
        prop_assert_eq!(bounded.account_bound(), Some(raw_acct.max(1)));

        for next in updates {
            bounded.set_account_bound(next);
            let expected = next.map(|bound| bound.max(1));
            prop_assert_eq!(bounded.account_bound(), expected);
            prop_assert_eq!(bounded.snapshot().max_concurrent_per_account, expected);
        }
    }

    #[test]
    fn permit_settle_yield_and_drop_accounting_invariants(
        allowance in 0u64..=10_000_000,
        yield_spends in prop::collection::vec(0u64..=10_000_000, 0..=8),
        final_spend in 0u64..=10_000_000,
        explicit_settle in any::<bool>(),
        classify_call in any::<bool>(),
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit =
            budget.acquire_charged_with_classification("world-a", "acct-a", allowance, classify_call);

        let mut charged = 0_u64;
        let mut expected_settled = 0_u64;

        for spend in yield_spends {
            let yielded = permit.yield_turn(spend);
            prop_assert!(!yielded);
            let delta = spend.saturating_sub(charged);
            charged = charged.max(spend);
            expected_settled = expected_settled.saturating_add(delta);
            prop_assert_eq!(budget.snapshot().in_flight, 1);
        }

        let completed_fuel = if explicit_settle {
            expected_settled = expected_settled.saturating_add(final_spend.saturating_sub(charged));
            permit.settle(final_spend);
            final_spend
        } else {
            expected_settled = expected_settled.saturating_add(allowance.saturating_sub(charged));
            drop(permit);
            allowance
        };

        let snap = budget.snapshot();
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert_eq!(snap.in_flight_max, 1);
        prop_assert_eq!(budget.waiting(), 0);

        let key = snap.keys.get("world-a");
        prop_assert!(key.is_some());
        if let Some(key) = key {
            prop_assert_eq!(key.in_flight, 0);
            prop_assert_eq!(key.admitted, 1);
            prop_assert_eq!(key.waits, 0);
            prop_assert_eq!(key.yields, 0);
            prop_assert_eq!(key.settled_fuel, expected_settled);
            prop_assert_eq!(
                key.long_call,
                classify_call && completed_fuel >= SHORT_CALL_THRESHOLD
            );
        }

        let acct = snap.accounts.get("acct-a");
        prop_assert!(acct.is_some());
        if let Some(acct) = acct {
            prop_assert_eq!(acct.in_flight, 0);
            prop_assert_eq!(acct.admitted, 1);
            prop_assert_eq!(acct.settled_fuel, expected_settled);
        }
    }

    #[test]
    fn adaptive_and_epoch_yield_turn_checks_and_classification(
        warmup in 1u64..=5_000_000,
        turn_fuel in 1u64..=5_000_000,
        probes in prop::collection::vec((any::<bool>(), 0u64..=6_000_000), 1..=6),
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));

        // Establish Short classification on the key first.
        let first =
            budget.acquire_charged_with_classification("world-adapt", "acct-adapt", 5_000_000, true);
        first.settle(1_000);

        let mut permit =
            budget.acquire_charged_with_classification("world-adapt", "acct-adapt", 5_000_000, true);

        let mut charged = 0_u64;
        let mut expected_checks = 0_u64;
        let mut expected_max_turn = 0_u64;
        let mut is_long = false;

        for (use_epoch, observed_fuel) in probes {
            expected_checks = expected_checks.saturating_add(1);
            let delta = observed_fuel.saturating_sub(charged);
            expected_max_turn = expected_max_turn.max(delta);

            if use_epoch {
                let yielded = permit.yield_turn_at_epoch(observed_fuel);
                prop_assert!(!yielded);
                is_long = true;
            } else {
                let yielded = permit.yield_turn_adaptively(observed_fuel, turn_fuel, warmup);
                prop_assert!(!yielded);
                let min_fuel = if is_long { turn_fuel } else { warmup };
                if delta >= min_fuel {
                    is_long = true;
                    charged = charged.max(observed_fuel);
                }
            }
        }

        permit.settle(1_000);

        let snap = budget.snapshot();
        let key = snap.keys.get("world-adapt");
        prop_assert!(key.is_some());
        if let Some(key) = key {
            prop_assert_eq!(key.admitted, 2);
            prop_assert_eq!(key.turn_checks, expected_checks);
            prop_assert_eq!(key.max_turn_fuel_spent, expected_max_turn);
            prop_assert_eq!(key.long_call, is_long);
        }
    }
}

#[test]
fn snapshot_saturates_u64_totals_and_handles_zero_capacity() {
    let mut keys = BTreeMap::new();
    let max_row = GuestBurnKeySnapshot {
        in_flight: 0,
        admitted: u64::MAX,
        waits: u64::MAX,
        settled_fuel: u64::MAX,
        yields: u64::MAX,
        turn_checks: u64::MAX,
        max_turn_fuel_spent: u64::MAX,
        long_call: true,
    };
    keys.insert(String::from("k1"), max_row.clone());
    keys.insert(String::from("k2"), max_row);

    let snap = GuestBurnSnapshot {
        max_concurrent: 0,
        max_concurrent_per_account: None,
        in_flight: 0,
        in_flight_max: 0,
        keys,
        accounts: BTreeMap::new(),
    };

    assert!(snap.is_saturated());
    assert_eq!(snap.available_slots(), 0);
    assert_eq!(snap.utilization_permille(), 0);
    assert_eq!(snap.total_admitted(), u64::MAX);
    assert_eq!(snap.total_waits(), u64::MAX);
    assert_eq!(snap.total_settled_fuel(), u64::MAX);
    assert_eq!(snap.total_yields(), u64::MAX);
    assert_eq!(snap.long_call_key_count(), 2);
}

#[test]
fn multi_key_shared_account_aggregation_and_debug_format() {
    let budget = Arc::new(GuestBurnBudget::new_with_account_bound(4, 2));
    let permit_one = budget.acquire_charged("world-1", "acct-shared", 10_000);
    let permit_two = budget.acquire_charged("world-2", "acct-shared", 20_000);

    let budget_dbg = format!("{budget:?}");
    assert!(budget_dbg.contains("GuestBurnBudget"));
    let permit_dbg = format!("{permit_one:?}");
    assert!(permit_dbg.contains("GuestBurnPermit"));
    assert!(permit_dbg.contains("world-1"));

    let mid = budget.snapshot();
    assert_eq!(mid.in_flight, 2);
    assert_eq!(mid.in_flight_max, 2);
    assert_eq!(mid.available_slots(), 2);
    assert_eq!(mid.utilization_permille(), 500);
    assert_eq!(mid.keys.get("world-1").map(|k| k.in_flight), Some(1));
    assert_eq!(mid.keys.get("world-2").map(|k| k.in_flight), Some(1));
    assert_eq!(
        mid.accounts.get("acct-shared").map(|a| a.in_flight),
        Some(2)
    );

    permit_one.settle(1_250);
    permit_two.settle(3_750);

    let done = budget.snapshot();
    assert_eq!(done.in_flight, 0);
    assert_eq!(done.in_flight_max, 2);
    assert_eq!(done.total_settled_fuel(), 5_000);
    assert_eq!(
        done.accounts.get("acct-shared").map(|a| a.settled_fuel),
        Some(5_000)
    );
    assert_eq!(
        done.accounts.get("acct-shared").map(|a| a.admitted),
        Some(2)
    );
}
