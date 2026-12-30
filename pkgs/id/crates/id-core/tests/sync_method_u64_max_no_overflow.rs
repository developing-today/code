//! Integration oracle verifying that `sync_method::choose` handles `u64::MAX`
//! chain and difference values without integer overflow.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{Estimate, SyncMethod, choose};

#[test]
fn extreme_u64_max_inputs_never_overflow() {
    let all_diff = Estimate {
        chains: u64::MAX,
        difference: u64::MAX,
        last_completed_sync_ms: Some(10),
    };
    assert_eq!(choose(&all_diff), SyncMethod::Log);

    let no_diff = Estimate {
        chains: u64::MAX,
        difference: 0,
        last_completed_sync_ms: Some(10),
    };
    assert_eq!(choose(&no_diff), SyncMethod::Range);
}
