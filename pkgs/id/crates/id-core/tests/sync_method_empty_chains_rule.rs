//! Integration oracle verifying that an empty bootstrapped chain set chooses
//! `Range` when `difference == 0` and `Log` for any non-zero difference.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{Estimate, SyncMethod, choose};

#[test]
fn empty_bootstrapped_chains_picks_range_only_at_zero_difference() {
    let zero_diff = Estimate {
        chains: 0,
        difference: 0,
        last_completed_sync_ms: Some(1),
    };
    assert_eq!(choose(&zero_diff), SyncMethod::Range);

    let one_diff = Estimate {
        chains: 0,
        difference: 1,
        last_completed_sync_ms: Some(1),
    };
    assert_eq!(choose(&one_diff), SyncMethod::Log);
}
