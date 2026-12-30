//! Property-based tests for `id_worlds::guest_burn`.

use std::collections::BTreeMap;
use std::sync::Arc;

use id_worlds::guest_burn::{
    GuestBurnBudget, GuestBurnKeySnapshot, GuestBurnSnapshot, default_max_concurrent,
};
use proptest::prelude::*;

fn arb_key_snapshot() -> impl Strategy<Value = GuestBurnKeySnapshot> {
    (
        0usize..=16,
        0u64..=100_000,
        0u64..=100_000,
        0u64..=1_000_000_000,
        0u64..=100_000,
        0u64..=100_000,
        0u64..=1_000_000,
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
    fn budget_clamps_zero_bounds_to_one(
        global_cap in 0usize..=64,
        account_cap in 0usize..=64,
        updated_account_cap in prop::option::of(0usize..=64),
    ) {
        let budget = GuestBurnBudget::new(global_cap);
        prop_assert_eq!(budget.max_concurrent(), global_cap.max(1));
        prop_assert_eq!(budget.account_bound(), None);
        prop_assert_eq!(budget.waiting(), 0);

        let bounded = GuestBurnBudget::new_with_account_bound(global_cap, account_cap);
        prop_assert_eq!(bounded.max_concurrent(), global_cap.max(1));
        prop_assert_eq!(bounded.account_bound(), Some(account_cap.max(1)));

        bounded.set_account_bound(updated_account_cap);
        prop_assert_eq!(
            bounded.account_bound(),
            updated_account_cap.map(|bound| bound.max(1))
        );
    }

    #[test]
    fn snapshot_utilization_and_slot_invariants(
        max_concurrent in 0usize..=1_000,
        in_flight in 0usize..=1_200,
        in_flight_max in 0usize..=1_200,
    ) {
        let snapshot = GuestBurnSnapshot {
            max_concurrent,
            max_concurrent_per_account: None,
            in_flight,
            in_flight_max,
            keys: BTreeMap::new(),
            accounts: BTreeMap::new(),
        };

        prop_assert_eq!(
            snapshot.available_slots(),
            max_concurrent.saturating_sub(in_flight)
        );
        prop_assert_eq!(snapshot.is_saturated(), in_flight >= max_concurrent);

        let permille = snapshot.utilization_permille();
        prop_assert!(permille <= 1_000);
        if max_concurrent == 0 || in_flight == 0 {
            prop_assert_eq!(permille, 0);
        } else if in_flight >= max_concurrent {
            prop_assert_eq!(permille, 1_000);
        }
    }

    #[test]
    fn snapshot_totals_match_saturating_sums(
        keys in prop::collection::btree_map("[a-z]{1,6}", arb_key_snapshot(), 0..=10),
    ) {
        let expected_admitted = keys
            .values()
            .fold(0u64, |acc, item| acc.saturating_add(item.admitted));
        let expected_waits = keys
            .values()
            .fold(0u64, |acc, item| acc.saturating_add(item.waits));
        let expected_fuel = keys
            .values()
            .fold(0u64, |acc, item| acc.saturating_add(item.settled_fuel));
        let expected_yields = keys
            .values()
            .fold(0u64, |acc, item| acc.saturating_add(item.yields));
        let expected_long_calls = keys.values().filter(|item| item.long_call).count();

        let snapshot = GuestBurnSnapshot {
            max_concurrent: 4,
            max_concurrent_per_account: Some(2),
            in_flight: 0,
            in_flight_max: 0,
            keys,
            accounts: BTreeMap::new(),
        };

        prop_assert_eq!(snapshot.total_admitted(), expected_admitted);
        prop_assert_eq!(snapshot.total_waits(), expected_waits);
        prop_assert_eq!(snapshot.total_settled_fuel(), expected_fuel);
        prop_assert_eq!(snapshot.total_yields(), expected_yields);
        prop_assert_eq!(snapshot.long_call_key_count(), expected_long_calls);
    }

    #[test]
    fn acquire_and_settle_tracks_exact_fuel_and_releases_slots(
        cap in 1usize..=8,
        spends in prop::collection::vec(0u64..=10_000_000, 1..=8),
    ) {
        let count = spends.len().min(cap);
        let budget = Arc::new(GuestBurnBudget::new(cap));
        let mut permits = Vec::with_capacity(count);

        for (idx, spend) in spends.iter().take(count).enumerate() {
            let key = format!("world-{idx}");
            permits.push((budget.acquire(&key, spend.saturating_add(1_000)), *spend));
        }

        let mid = budget.snapshot();
        prop_assert_eq!(mid.in_flight, count);
        prop_assert_eq!(mid.in_flight_max, count);
        prop_assert_eq!(mid.available_slots(), cap - count);
        prop_assert_eq!(budget.waiting(), 0);

        let mut expected_total_fuel = 0u64;
        for (permit, spend) in permits {
            expected_total_fuel = expected_total_fuel.saturating_add(spend);
            permit.settle(spend);
        }

        let after = budget.snapshot();
        prop_assert_eq!(after.in_flight, 0);
        prop_assert_eq!(after.in_flight_max, count);
        prop_assert_eq!(after.total_admitted(), count as u64);
        prop_assert_eq!(after.total_waits(), 0);
        prop_assert_eq!(after.total_settled_fuel(), expected_total_fuel);
    }

    #[test]
    fn yield_turn_then_unsettled_drop_never_double_charges(
        allowance in 0u64..=10_000_000,
        partial_spend in 0u64..=10_000_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        {
            let mut permit = budget.acquire("world-drop", allowance);
            // With no waiters, yield_turn is work-conserving and returns false,
            // while charging partial_spend immediately.
            let yielded = permit.yield_turn(partial_spend);
            prop_assert!(!yielded);
        }

        let snapshot = budget.snapshot();
        prop_assert_eq!(snapshot.in_flight, 0);
        prop_assert_eq!(snapshot.total_admitted(), 1);
        // Drop charges allowance.saturating_sub(partial_spend), so total is allowance.max(partial_spend).
        prop_assert_eq!(snapshot.total_settled_fuel(), allowance.max(partial_spend));
    }

    #[test]
    fn yield_turn_at_epoch_tracks_turn_checks_and_max_delta(
        observations in prop::collection::vec(0u64..=5_000_000, 1..=12),
        final_spend in 0u64..=5_000_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let mut permit = budget.acquire("world-epoch", final_spend.saturating_add(1_000));
        let mut expected_max = 0u64;
        for &obs in &observations {
            expected_max = expected_max.max(obs);
            let yielded = permit.yield_turn_at_epoch(obs);
            prop_assert!(!yielded);
        }
        permit.settle(final_spend);

        let snapshot = budget.snapshot();
        let key_snap = snapshot
            .keys
            .get("world-epoch")
            .ok_or_else(|| TestCaseError::fail("missing world-epoch key snapshot"))?;
        prop_assert_eq!(key_snap.turn_checks, observations.len() as u64);
        prop_assert_eq!(key_snap.max_turn_fuel_spent, expected_max);
        prop_assert_eq!(key_snap.settled_fuel, final_spend);
    }

    #[test]
    fn acquire_charged_aggregates_keys_under_shared_account(
        spend_a in 0u64..=5_000_000,
        spend_b in 0u64..=5_000_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new_with_account_bound(4, 2));
        let p_a = budget.acquire_charged("world-a", "acct-shared", spend_a);
        let p_b = budget.acquire_charged("world-b", "acct-shared", spend_b);
        p_a.settle(spend_a);
        p_b.settle(spend_b);

        let snapshot = budget.snapshot();
        let acct = snapshot
            .accounts
            .get("acct-shared")
            .ok_or_else(|| TestCaseError::fail("missing acct-shared snapshot"))?;
        prop_assert_eq!(acct.in_flight, 0);
        prop_assert_eq!(acct.admitted, 2);
        prop_assert_eq!(acct.settled_fuel, spend_a + spend_b);

        let ka = snapshot
            .keys
            .get("world-a")
            .ok_or_else(|| TestCaseError::fail("missing world-a snapshot"))?;
        let kb = snapshot
            .keys
            .get("world-b")
            .ok_or_else(|| TestCaseError::fail("missing world-b snapshot"))?;
        prop_assert_eq!(ka.settled_fuel, spend_a);
        prop_assert_eq!(kb.settled_fuel, spend_b);
    }
}

#[test]
fn default_max_concurrent_is_at_least_one() {
    assert!(default_max_concurrent() >= 1);
}
