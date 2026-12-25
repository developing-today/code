#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_worlds::guest_burn::{GuestBurnBudget, default_max_concurrent};

#[test]
fn guest_burn_budget_clamps_zero_and_tracks_in_flight_permits() {
    assert!(default_max_concurrent() >= 1);

    let budget = Arc::new(GuestBurnBudget::new(0));
    let p1 = budget.acquire("world-a", 1_000);
    drop(p1);

    let acct_budget = Arc::new(GuestBurnBudget::new_with_account_bound(4, 2));
    let a = acct_budget.acquire_charged("world-a", "acct-1", 500);
    let b = acct_budget.acquire_charged("world-b", "acct-1", 500);
    drop(a);
    drop(b);
}
