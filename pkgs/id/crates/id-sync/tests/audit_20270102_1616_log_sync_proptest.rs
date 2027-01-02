//! Property-based audit suite for `id_sync::log_sync`
//! (Crate Audit 1A `id-sync`, run `20270102-1616`, Refs #4406).
//!
//! Covers:
//! - `SYNC_ALPN` / `SYNC_ALPN_V2` separation, `SESSION_DEADLINE` constant, and
//!   `Tally::default()` / equality invariants.
//! - `Outcome::completed_session` exact projection of `sent_operations`,
//!   `received_operations`, `method`, and `completed_ms` across `u32`/`u64` bounds.
//! - `Initiator::new()` / `from_history()` / `note_local_writes()` / `estimate()`
//!   serialization round-trip, topic isolation, and saturating write accumulation.
//! - `SyncError` `Display` formatting non-emptiness and detail preservation
//!   across all error variants.

use std::time::Duration;

use id_core::sync_history::SyncHistory;
use id_core::sync_method::{SyncMethod, choose};
use id_sync::log_sync::{
    Initiator, Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally,
};
use iroh::SecretKey;
use p2panda_core::Hash;
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

#[test]
fn log_sync_protocol_constants_and_default_tally_invariants() {
    assert_eq!(SYNC_ALPN, b"/id-sync/1");
    assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));

    let tally = Tally::default();
    assert_eq!(
        tally,
        Tally {
            accepted: 0,
            duplicates: 0,
            held: 0,
            refused: 0,
            forks: 0,
            voided: 0,
        }
    );
}

proptest! {
    #[test]
    fn prop_outcome_completed_session_projects_metrics_and_method_faithfully(
        use_log in any::<bool>(),
        completed_ms in any::<u64>(),
        sent_ops in any::<u32>(),
        recv_ops in any::<u32>(),
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let method = if use_log {
            SyncMethod::Log
        } else {
            SyncMethod::Range
        };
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
                received_operations: recv_ops,
                ..LogSyncMetrics::default()
            },
        };

        let session = outcome.completed_session(completed_ms);
        prop_assert_eq!(session.completed_ms, completed_ms);
        prop_assert_eq!(session.method, method);
        prop_assert_eq!(session.sent, u64::from(sent_ops));
        prop_assert_eq!(session.received, u64::from(recv_ops));
    }

    #[test]
    fn prop_initiator_round_trips_history_and_isolates_topics(
        topic_a_bytes in any::<[u8; 32]>(),
        topic_b_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        writes_a in prop::collection::vec(0u64..1_000, 0..8),
        chains in 0u64..5_000,
        now_ms in 0u64..10_000_000,
    ) {
        prop_assume!(topic_a_bytes != topic_b_bytes);

        let topic_a = Hash::from_bytes(topic_a_bytes);
        let topic_b = Hash::from_bytes(topic_b_bytes);
        let peer = SecretKey::from_bytes(&peer_seed).public();

        let mut initiator = Initiator::new();
        let baseline_b = initiator.estimate(topic_b, peer, chains, now_ms);
        prop_assert_eq!(baseline_b.chains, chains);
        prop_assert_eq!(baseline_b.last_completed_sync_ms, None);
        prop_assert_eq!(choose(&baseline_b), SyncMethod::Log);

        for &count in &writes_a {
            initiator.note_local_writes(topic_a, count);
        }
        // Writing to topic_a must never alter topic_b's estimate.
        prop_assert_eq!(initiator.estimate(topic_b, peer, chains, now_ms), baseline_b);

        // History byte round-trip preserves Initiator equality and estimates.
        let Ok(encoded) = initiator.history().to_bytes() else {
            return Err(TestCaseError::fail("SyncHistory::to_bytes failed"));
        };
        let Ok(decoded) = SyncHistory::from_bytes(&encoded) else {
            return Err(TestCaseError::fail("SyncHistory::from_bytes failed"));
        };
        let restored = Initiator::from_history(decoded);
        prop_assert_eq!(&restored, &initiator);
        prop_assert_eq!(
            restored.estimate(topic_a, peer, chains, now_ms),
            initiator.estimate(topic_a, peer, chains, now_ms)
        );
    }

    #[test]
    fn prop_initiator_handles_saturating_write_boundaries_without_panic(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        chains in 0u64..1_000,
        now_ms in any::<u64>(),
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let peer = SecretKey::from_bytes(&peer_seed).public();
        let mut initiator = Initiator::new();
        initiator.note_local_writes(topic, u64::MAX);
        initiator.note_local_writes(topic, 1);

        let est = initiator.estimate(topic, peer, chains, now_ms);
        prop_assert_eq!(est.chains, chains);
        prop_assert_eq!(choose(&est), SyncMethod::Log);
    }

    #[test]
    fn prop_sync_error_display_is_non_empty_and_preserves_detail(
        secs in 1u64..3_600,
        detail in "[a-zA-Z0-9 _:/-]{1,32}",
    ) {
        let errors = [
            SyncError::Timeout(Duration::from_secs(secs)),
            SyncError::Connect(detail.clone()),
            SyncError::Stream(detail.clone()),
            SyncError::Frame(detail.clone()),
            SyncError::Refused(SyncMethod::Log),
            SyncError::PullRefused,
            SyncError::Mismatch {
                requested: SyncMethod::Log,
                answered: SyncMethod::Range,
            },
            SyncError::Range(detail.clone()),
            SyncError::Store(detail.clone()),
            SyncError::LogSync(detail.clone()),
        ];

        for err in &errors {
            let rendered = err.to_string();
            prop_assert!(!rendered.is_empty());
        }
        prop_assert!(errors[1].to_string().contains(&detail));
        prop_assert!(errors[2].to_string().contains(&detail));
        prop_assert!(errors[3].to_string().contains(&detail));
        prop_assert!(errors[7].to_string().contains(&detail));
        prop_assert!(errors[8].to_string().contains(&detail));
        prop_assert!(errors[9].to_string().contains(&detail));
    }
}
