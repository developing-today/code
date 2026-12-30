//! Integration oracle verifying that `sync_method::choose` always selects
//! `SyncMethod::Log` when `last_completed_sync_ms` is `None`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{Estimate, SyncMethod, choose};

#[test]
fn unbootstrapped_peer_always_chooses_log_sync() {
    for (chains, difference) in [(0, 0), (1000, 0), (10_000, 1), (u64::MAX, 0)] {
        let est = Estimate {
            chains,
            difference,
            last_completed_sync_ms: None,
        };
        assert_eq!(choose(&est), SyncMethod::Log);
    }
}
