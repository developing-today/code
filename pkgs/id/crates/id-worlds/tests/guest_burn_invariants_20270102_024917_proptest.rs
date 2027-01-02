//! Property-based invariants for `id_worlds::guest_burn` (Wave 215 audit, Refs #20785).

use std::collections::BTreeMap;
use std::sync::Arc;

use id_worlds::guest_burn::{
    GuestBurnBudget, GuestBurnKeySnapshot, GuestBurnSnapshot, default_max_concurrent,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_key_snapshot() -> impl Strategy<Value = GuestBurnKeySnapshot> {
    (
        0_usize..=16,
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<bool>(),
    )
        .prop_map(
            |(
                in_flight,
                admitted,
                waits,
                settled_fuel,
                yields,
                turn_checks,
                max_turn_fuel_spent,
                long_call,
            )| GuestBurnKeySnapshot {
                in_flight,
                admitted,
                waits,
                settled_fuel,
                yields,
                turn_checks,
                max_turn_fuel_spent,
                long_call,
            },
        )
}

proptest! {
    #[test]
    fn budget_clamps_zero_bounds_and_updates_account_bound(
        max_conc in 0_usize..=64,
        acct_bound in 0_usize..=64,
        updated_bound in prop::option::of(0_usize..=64),
    ) {
        let budget = GuestBurnBudget::new(max_conc);
        prop_assert_eq!(budget.max_concurrent(), max_conc.max(1));
        prop_assert_eq!(budget.account_bound(), None);

        let bounded = GuestBurnBudget::new_with_account_bound(max_conc, acct_bound);
        prop_assert_eq!(bounded.max_concurrent(), max_conc.max(1));
        prop_assert_eq!(bounded.account_bound(), Some(acct_bound.max(1)));

        bounded.set_account_bound(updated_bound);
        let expected_updated = updated_bound.map(|b| b.max(1));
        prop_assert_eq!(bounded.account_bound(), expected_updated);
        prop_assert_eq!(bounded.snapshot().max_concurrent_per_account, expected_updated);
    }

    #[test]
    fn acquire_settle_and_drop_preserve_accounting_invariants(
        ops in prop::collection::vec(
            (arb_ident(), arb_ident(), 0_u64..=10_000_000, 0_u64..=10_000_000, any::<bool>()),
            1..=16,
        ),
    ) {
        let budget = Arc::new(GuestBurnBudget::new(4));
        let mut expected_key_fuel: BTreeMap<String, u64> = BTreeMap::new();
        let mut expected_acct_fuel: BTreeMap<String, u64> = BTreeMap::new();
        let mut total_expected_fuel: u64 = 0;

        for (key, account, allowance, spent, explicit_settle) in &ops {
            let permit = budget.acquire_charged(key, account, *allowance);
            let during = budget.snapshot();
            prop_assert_eq!(during.in_flight, 1);
            prop_assert!(during.in_flight_max >= 1);
            prop_assert_eq!(budget.waiting(), 0);

            let charged = if *explicit_settle {
                permit.settle(*spent);
                *spent
            } else {
                drop(permit);
                *allowance
            };

            let key_entry = expected_key_fuel.entry(key.clone()).or_insert(0);
            *key_entry = key_entry.saturating_add(charged);
            let acct_entry = expected_acct_fuel.entry(account.clone()).or_insert(0);
            *acct_entry = acct_entry.saturating_add(charged);
            total_expected_fuel = total_expected_fuel.saturating_add(charged);
        }

        let after = budget.snapshot();
        prop_assert_eq!(after.in_flight, 0);
        prop_assert_eq!(after.total_admitted(), u64::try_from(ops.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(after.total_waits(), 0);
        prop_assert_eq!(after.total_settled_fuel(), total_expected_fuel);
        for (key, expected) in &expected_key_fuel {
            prop_assert_eq!(after.keys.get(key).map(|s| s.settled_fuel), Some(*expected));
            prop_assert_eq!(after.keys.get(key).map(|s| s.in_flight), Some(0));
        }
        for (acct, expected) in &expected_acct_fuel {
            prop_assert_eq!(after.accounts.get(acct).map(|s| s.settled_fuel), Some(*expected));
            prop_assert_eq!(after.accounts.get(acct).map(|s| s.in_flight), Some(0));
        }
    }

    #[test]
    fn snapshot_utilization_saturation_and_aggregate_totals(
        max_concurrent in 0_usize..=128,
        in_flight in 0_usize..=160,
        keys in prop::collection::btree_map(arb_ident(), arb_key_snapshot(), 0..=12),
    ) {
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

        let util = snap.utilization_permille();
        prop_assert!(util <= 1_000);
        if max_concurrent == 0 || in_flight == 0 {
            prop_assert_eq!(util, 0);
        } else if in_flight >= max_concurrent {
            prop_assert_eq!(util, 1_000);
        }

        let exp_admitted = keys.values().fold(0_u64, |acc, k| acc.saturating_add(k.admitted));
        let exp_waits = keys.values().fold(0_u64, |acc, k| acc.saturating_add(k.waits));
        let exp_fuel = keys.values().fold(0_u64, |acc, k| acc.saturating_add(k.settled_fuel));
        let exp_yields = keys.values().fold(0_u64, |acc, k| acc.saturating_add(k.yields));
        let exp_long = keys.values().filter(|k| k.long_call).count();

        prop_assert_eq!(snap.total_admitted(), exp_admitted);
        prop_assert_eq!(snap.total_waits(), exp_waits);
        prop_assert_eq!(snap.total_settled_fuel(), exp_fuel);
        prop_assert_eq!(snap.total_yields(), exp_yields);
        prop_assert_eq!(snap.long_call_key_count(), exp_long);
    }

    #[test]
    fn yield_turn_without_waiters_is_work_conserving_and_deduplicates_fuel(
        key in arb_ident(),
        mid_fuel in 0_u64..=5_000_000,
        final_fuel in 0_u64..=5_000_000,
        epoch_obs in 0_u64..=5_000_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit = budget.acquire(&key, 10_000_000);

        let gave_way_1 = permit.yield_turn(mid_fuel);
        prop_assert!(!gave_way_1, "uncontended yield_turn must not give way");

        let gave_way_2 = permit.yield_turn_at_epoch(epoch_obs);
        prop_assert!(!gave_way_2, "uncontended yield_turn_at_epoch must not give way");

        permit.settle(final_fuel);

        let snap = budget.snapshot();
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert_eq!(snap.total_yields(), 0);
        let expected_settled = mid_fuel.max(final_fuel);
        prop_assert_eq!(snap.keys.get(&key).map(|k| k.settled_fuel), Some(expected_settled));
        prop_assert_eq!(snap.keys.get(&key).map(|k| k.turn_checks), Some(1));
    }

    #[test]
    fn default_and_shared_budget_always_admit_at_least_one(_dummy in Just(())) {
        prop_assert!(default_max_concurrent() >= 1);
        prop_assert!(GuestBurnBudget::shared().max_concurrent() >= 1);
    }
}
