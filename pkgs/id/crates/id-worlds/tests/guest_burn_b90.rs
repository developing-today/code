#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_worlds::guest_burn::{GuestBurnBudget, default_max_concurrent};

#[test]
fn default_and_clamped_bounds_are_at_least_one() {
    assert!(default_max_concurrent() >= 1);

    let clamped = GuestBurnBudget::new(0);
    assert_eq!(clamped.max_concurrent(), 1);
    assert_eq!(clamped.account_bound(), None);

    let bounded = GuestBurnBudget::new_with_account_bound(4, 0);
    assert_eq!(bounded.max_concurrent(), 4);
    assert_eq!(bounded.account_bound(), Some(1));
}

#[test]
fn set_account_bound_updates_and_clears_configuration() {
    let budget = GuestBurnBudget::new(4);
    assert_eq!(budget.account_bound(), None);

    budget.set_account_bound(Some(2));
    assert_eq!(budget.account_bound(), Some(2));

    budget.set_account_bound(None);
    assert_eq!(budget.account_bound(), None);
}

#[test]
fn acquire_and_settle_update_snapshot_counters() {
    let budget = Arc::new(GuestBurnBudget::new_with_account_bound(2, 2));
    assert_eq!(budget.waiting(), 0);

    let permit = budget.acquire("world-a", 10_000);
    let mid = budget.snapshot();
    assert_eq!(mid.max_concurrent, 2);
    assert_eq!(mid.max_concurrent_per_account, Some(2));
    assert_eq!(mid.in_flight, 1);
    assert_eq!(mid.in_flight_max, 1);
    assert_eq!(mid.keys.get("world-a").unwrap().in_flight, 1);
    assert_eq!(mid.keys.get("world-a").unwrap().admitted, 1);

    permit.settle(2_500);
    let after = budget.snapshot();
    assert_eq!(after.in_flight, 0);
    assert_eq!(after.in_flight_max, 1);
    assert_eq!(after.keys.get("world-a").unwrap().settled_fuel, 2_500);
}
