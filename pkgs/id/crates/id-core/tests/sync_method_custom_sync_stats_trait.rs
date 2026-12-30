//! Integration oracle verifying that any caller implementing `SyncStats`
//! drives `sync_method::choose` identically to `Estimate`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{SyncMethod, SyncStats, choose};

struct CustomPeerStats {
    c: u64,
    d: u64,
    synced: Option<u64>,
}

impl SyncStats for CustomPeerStats {
    fn chain_count(&self) -> u64 {
        self.c
    }

    fn estimated_difference(&self) -> u64 {
        self.d
    }

    fn last_completed_sync_ms(&self) -> Option<u64> {
        self.synced
    }
}

#[test]
fn custom_sync_stats_trait_impl_matches_crossover_rule() {
    let range_peer = CustomPeerStats {
        c: 2000,
        d: 70,
        synced: Some(42),
    };
    assert_eq!(choose(&range_peer), SyncMethod::Range);

    let log_peer = CustomPeerStats {
        c: 2000,
        d: 71,
        synced: Some(42),
    };
    assert_eq!(choose(&log_peer), SyncMethod::Log);
}
