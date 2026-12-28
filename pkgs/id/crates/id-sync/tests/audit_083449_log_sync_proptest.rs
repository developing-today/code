#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::log_sync` (Run 76, seed `b91a8fe8606de3ea`).

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_core::sync_history::SyncHistory;
use id_core::sync_method::SyncMethod;
use id_sync::log_sync::{
    Initiator, Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally,
};
use iroh_base::EndpointId;
use p2panda_core::Hash;
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

fn arb_method() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

fn endpoint_from_seed(seed: [u8; 32]) -> EndpointId {
    let key = SigningKey::from_bytes(&seed);
    EndpointId::from_bytes(&key.verifying_key().to_bytes()).unwrap()
}

proptest! {
    #[test]
    fn outcome_completed_session_preserves_counts_method_and_timestamp(
        method in arb_method(),
        sent_ops in any::<u32>(),
        recv_ops in any::<u32>(),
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
                outbound_operations: sent_ops,
                outbound_bytes: 0,
                inbound_operations: recv_ops,
                inbound_bytes: 0,
                sent_operations: sent_ops,
                sent_bytes: 0,
                received_operations: recv_ops,
                received_bytes: 0,
            },
        };

        let completed = outcome.completed_session(completed_ms);
        prop_assert_eq!(completed.completed_ms, completed_ms);
        prop_assert_eq!(completed.sent, u64::from(sent_ops));
        prop_assert_eq!(completed.received, u64::from(recv_ops));
        prop_assert_eq!(completed.method, method);
    }

    #[test]
    fn initiator_fresh_estimate_has_no_last_completed_sync_and_preserves_chains(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        chains in any::<u64>(),
        now_ms in any::<u64>(),
        local_writes in prop::collection::vec(0u64..1000u64, 0..=8),
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let peer = endpoint_from_seed(peer_seed);
        let mut init = Initiator::new();

        let est0 = init.estimate(topic, peer, chains, now_ms);
        prop_assert_eq!(est0.chains, chains);
        prop_assert_eq!(est0.last_completed_sync_ms, None);

        for count in local_writes {
            init.note_local_writes(topic, count);
        }
        // Unbootstrapped peers still have no last_completed_sync_ms.
        let est1 = init.estimate(topic, peer, chains, now_ms);
        prop_assert_eq!(est1.chains, chains);
        prop_assert_eq!(est1.last_completed_sync_ms, None);

        // Round-trip through from_history(history().clone()) preserves equality.
        let cloned = Initiator::from_history(init.history().clone());
        prop_assert_eq!(&cloned, &init);
        prop_assert_eq!(cloned.estimate(topic, peer, chains, now_ms), est1);
    }

    #[test]
    fn initiator_tracks_local_writes_after_completed_session(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        chains in 1u64..100u64,
        t0 in 1_000u64..100_000u64,
        dt in 0u64..10_000u64,
        w1 in 0u64..500u64,
        w2 in 0u64..500u64,
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let peer = endpoint_from_seed(peer_seed);

        let mut history = SyncHistory::default();
        let outcome = Outcome {
            method: SyncMethod::Log,
            received: Tally::default(),
            metrics: LogSyncMetrics::default(),
        };
        history.complete(topic.as_bytes(), peer.as_bytes(), outcome.completed_session(t0));

        let mut init = Initiator::from_history(history);
        let est_before = init.estimate(topic, peer, chains, t0.saturating_add(dt));
        prop_assert_eq!(est_before.last_completed_sync_ms, Some(t0));
        prop_assert_eq!(est_before.chains, chains);

        init.note_local_writes(topic, w1);
        let est_mid = init.estimate(topic, peer, chains, t0.saturating_add(dt));
        prop_assert!(est_mid.difference >= est_before.difference);

        init.note_local_writes(topic, w2);
        let est_after = init.estimate(topic, peer, chains, t0.saturating_add(dt));
        prop_assert!(est_after.difference >= est_mid.difference);
    }

    #[test]
    fn sync_error_display_is_non_empty_for_all_variants(
        secs in 0u64..3600u64,
        msg in "[a-z0-9 _-]{0,32}",
        m1 in arb_method(),
        m2 in arb_method(),
    ) {
        let errs = [
            SyncError::Timeout(Duration::from_secs(secs)),
            SyncError::Connect(msg.clone()),
            SyncError::Stream(msg.clone()),
            SyncError::Frame(msg.clone()),
            SyncError::Refused(m1),
            SyncError::PullRefused,
            SyncError::Mismatch { requested: m1, answered: m2 },
            SyncError::Range(msg.clone()),
            SyncError::Store(msg.clone()),
            SyncError::LogSync(msg),
        ];
        for err in &errs {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}

#[test]
fn log_sync_constants_and_tally_default_are_stable() {
    assert_eq!(SYNC_ALPN, b"/id-sync/1");
    assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));
    let t = Tally::default();
    assert_eq!(
        (
            t.accepted,
            t.duplicates,
            t.held,
            t.refused,
            t.forks,
            t.voided
        ),
        (0, 0, 0, 0, 0, 0)
    );
}
