//! Integration oracle verifying the exact `CROSSOVER_PER_THOUSAND == 35`
//! boundary in `sync_method::choose`: Range at and below 0.035*C, Log above.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{CROSSOVER_PER_THOUSAND, Estimate, SyncMethod, choose};

#[test]
fn choose_switches_strictly_above_35_per_thousand() {
    assert_eq!(CROSSOVER_PER_THOUSAND, 35);

    let at_boundary = Estimate {
        chains: 1000,
        difference: 35,
        last_completed_sync_ms: Some(1_700_000_000_000),
    };
    assert_eq!(choose(&at_boundary), SyncMethod::Range);

    let above_boundary = Estimate {
        chains: 1000,
        difference: 36,
        last_completed_sync_ms: Some(1_700_000_000_000),
    };
    assert_eq!(choose(&above_boundary), SyncMethod::Log);
}
