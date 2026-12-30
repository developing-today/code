//! Property-based tests for `id_sync::log_sync` (`Outcome::completed_session`,
//! `Initiator` history/estimate delegation, `Tally` defaults, and protocol constants).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_core::sync_history::SyncHistory;
use id_core::sync_method::SyncMethod;
use id_sync::log_sync::{Initiator, Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use iroh_base::SecretKey;
use p2panda_core::Hash;
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

fn arb_sync_method() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

proptest! {
    #[test]
    fn outcome_completed_session_preserves_counts_timestamp_and_method(
        method in arb_sync_method(),
        sent_ops in any::<u32>(),
        received_ops in any::<u32>(),
        completed_ms in any::<u64>(),
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let outcome = Outcome {
            method,
            received: Tally {
                accepted,
                duplicates,
                held,
                refused,
                forks,
                voided,
            },
            metrics: LogSyncMetrics {
                sent_operations: sent_ops,
                received_operations: received_ops,
                ..LogSyncMetrics::default()
            },
        };

        let completed = outcome.completed_session(completed_ms);
        prop_assert_eq!(completed.completed_ms, completed_ms);
        prop_assert_eq!(completed.sent, u64::from(sent_ops));
        prop_assert_eq!(completed.received, u64::from(received_ops));
        prop_assert_eq!(completed.method, method);
    }

    #[test]
    fn initiator_delegates_writes_and_estimates_identically_to_sync_history(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        writes in prop::collection::vec(0_u64..=10_000, 0..=8),
        chains in 0_u64..=1_000,
        now_ms in any::<u64>(),
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let peer = SecretKey::from_bytes(&peer_seed).public();

        let mut initiator = Initiator::new();
        let mut direct = SyncHistory::default();

        for events in &writes {
            initiator.note_local_writes(topic, *events);
            direct.note_local_writes(topic.as_bytes(), *events);
        }

        prop_assert_eq!(initiator.history(), &direct);
        prop_assert_eq!(
            initiator.estimate(topic, peer, chains, now_ms),
            direct.estimate(topic.as_bytes(), peer.as_bytes(), chains, now_ms),
        );

        let resumed = Initiator::from_history(direct.clone());
        prop_assert_eq!(resumed.history(), &direct);
        prop_assert_eq!(resumed, initiator);
    }
}

#[test]
fn log_sync_constants_and_tally_default() {
    assert_eq!(SYNC_ALPN, b"/id-sync/1");
    assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));

    let tally = Tally::default();
    assert_eq!(tally.accepted, 0);
    assert_eq!(tally.duplicates, 0);
    assert_eq!(tally.held, 0);
    assert_eq!(tally.refused, 0);
    assert_eq!(tally.forks, 0);
    assert_eq!(tally.voided, 0);
    assert_eq!(Initiator::new(), Initiator::default());
}
