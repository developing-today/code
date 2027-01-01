//! Property-based audit tests for `id_sync::log_sync` (Run 197).
//!
//! Covers `Outcome::completed_session` metric projection, `Initiator` history
//! persistence and local-write accounting, `Tally` default/equality invariants,
//! versioned ALPN/deadline constants, and `SyncError` formatting contracts
//! (Refs #1537, #2245, #3199, #4406, #8750, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn sync_method_strategy() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

fn tally_strategy() -> impl Strategy<Value = Tally> {
    (
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
    )
        .prop_map(
            |(accepted, duplicates, held, refused, forks, voided)| Tally {
                accepted,
                duplicates,
                held,
                refused,
                forks,
                voided,
            },
        )
}

fn endpoint_id_from_seed(seed: [u8; 32]) -> EndpointId {
    let key = SigningKey::from_bytes(&seed);
    EndpointId::from_bytes(&key.verifying_key().to_bytes()).expect("valid ed25519 verifying key")
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn prop_outcome_completed_session_preserves_counts_timestamp_and_method(
        method in sync_method_strategy(),
        received in tally_strategy(),
        sent_operations in 0u32..1_000_000u32,
        received_operations in 0u32..1_000_000u32,
        completed_ms in any::<u64>(),
    ) {
        let metrics = LogSyncMetrics {
            sent_operations,
            received_operations,
            ..LogSyncMetrics::default()
        };
        let outcome = Outcome {
            method,
            received,
            metrics,
        };
        let completed = outcome.completed_session(completed_ms);
        prop_assert_eq!(completed.completed_ms, completed_ms);
        prop_assert_eq!(completed.method, method);
        prop_assert_eq!(completed.sent, u64::try_from(sent_operations).unwrap());
        prop_assert_eq!(completed.received, u64::try_from(received_operations).unwrap());
    }

    #[test]
    fn prop_initiator_history_roundtrip_and_estimate_determinism(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        writes in prop::collection::vec(0u64..10_000u64, 0..=8),
        chains in 1u64..=64u64,
        now_ms in 1_000u64..10_000_000u64,
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let peer = endpoint_id_from_seed(peer_seed);

        let mut initiator = Initiator::new();
        prop_assert_eq!(&initiator, &Initiator::default());
        prop_assert_eq!(&initiator, &Initiator::from_history(SyncHistory::default()));

        for n in writes {
            initiator.note_local_writes(topic, n);
        }

        let est_before = initiator.estimate(topic, peer, chains, now_ms);
        let encoded = initiator.history().to_bytes().expect("history encodes");
        let restored_history = SyncHistory::from_bytes(&encoded).expect("history decodes");
        let restored = Initiator::from_history(restored_history);

        prop_assert_eq!(&restored, &initiator);
        prop_assert_eq!(restored.estimate(topic, peer, chains, now_ms), est_before);
    }

    #[test]
    fn prop_tally_default_and_copy_invariants(tally in tally_strategy()) {
        let zero = Tally::default();
        prop_assert_eq!(zero.accepted, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.held, 0);
        prop_assert_eq!(zero.refused, 0);
        prop_assert_eq!(zero.forks, 0);
        prop_assert_eq!(zero.voided, 0);

        let copied = tally;
        prop_assert_eq!(copied, tally);
    }

    #[test]
    fn prop_alpn_constants_and_sync_error_display_invariants(
        secs in 1u64..=3_600u64,
        msg in "[a-zA-Z0-9 _:-]{1,32}",
        method in sync_method_strategy(),
    ) {
        prop_assert_eq!(SYNC_ALPN, b"/id-sync/1");
        prop_assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));

        let other = match method {
            SyncMethod::Log => SyncMethod::Range,
            SyncMethod::Range => SyncMethod::Log,
        };
        let errors = [
            SyncError::Timeout(Duration::from_secs(secs)),
            SyncError::Connect(msg.clone()),
            SyncError::Stream(msg.clone()),
            SyncError::Frame(msg.clone()),
            SyncError::Refused(method),
            SyncError::PullRefused,
            SyncError::Mismatch {
                requested: method,
                answered: other,
            },
            SyncError::Range(msg.clone()),
            SyncError::Store(msg.clone()),
            SyncError::LogSync(msg),
        ];
        for err in errors {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}
