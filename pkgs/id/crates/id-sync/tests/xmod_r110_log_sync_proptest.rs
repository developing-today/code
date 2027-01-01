//! Property-based tests for [`id_sync::log_sync`].
//!
//! Covers protocol ALPN/deadline constants, [`Tally`] defaults, [`Outcome::completed_session`]
//! metric conversion invariants, [`Initiator`] history/estimate/persistence invariants, and
//! [`SyncError`] display formatting across all variants.

use std::time::Duration;

use id_core::sync_history::SyncHistory;
use id_core::sync_method::SyncMethod;
use id_sync::log_sync::{
    Initiator, Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally,
};
use iroh_base::SecretKey;
use p2panda_core::Hash;
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

/// Builds an arbitrary [`SyncMethod`].
fn arb_sync_method() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

/// Builds an arbitrary [`Tally`].
fn arb_tally() -> impl Strategy<Value = Tally> {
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

/// Builds an arbitrary [`LogSyncMetrics`].
fn arb_metrics() -> impl Strategy<Value = LogSyncMetrics> {
    (
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
        any::<u32>(),
    )
        .prop_map(
            |(
                outbound_operations,
                outbound_bytes,
                inbound_operations,
                inbound_bytes,
                sent_operations,
                sent_bytes,
                received_operations,
                received_bytes,
            )| LogSyncMetrics {
                outbound_operations,
                outbound_bytes,
                inbound_operations,
                inbound_bytes,
                sent_operations,
                sent_bytes,
                received_operations,
                received_bytes,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn outcome_completed_session_preserves_counts_and_alpn_constants(
        method in arb_sync_method(),
        received in arb_tally(),
        metrics in arb_metrics(),
        completed_ms in any::<u64>(),
    ) {
        prop_assert_eq!(SYNC_ALPN, b"/id-sync/1");
        prop_assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));

        let zero_tally = Tally::default();
        prop_assert_eq!(zero_tally.accepted, 0);
        prop_assert_eq!(zero_tally.duplicates, 0);
        prop_assert_eq!(zero_tally.held, 0);
        prop_assert_eq!(zero_tally.refused, 0);
        prop_assert_eq!(zero_tally.forks, 0);
        prop_assert_eq!(zero_tally.voided, 0);

        let sent_expected = u64::from(metrics.sent_operations);
        let recv_expected = u64::from(metrics.received_operations);
        let outcome = Outcome {
            method,
            received,
            metrics,
        };
        let completed = outcome.completed_session(completed_ms);
        prop_assert_eq!(completed.completed_ms, completed_ms);
        prop_assert_eq!(completed.sent, sent_expected);
        prop_assert_eq!(completed.received, recv_expected);
        prop_assert_eq!(completed.method, method);
    }

    #[test]
    fn initiator_unbootstrapped_estimate_and_history_persistence_roundtrip(
        topic_seed in prop::array::uniform32(any::<u8>()),
        peer_seed in prop::array::uniform32(any::<u8>()),
        chains in 0u64..10_000u64,
        completed_ms in 1u64..1_000_000_000u64,
        delta_ms in 0u64..3_600_000u64,
        sent_ops in 0u32..50_000u32,
        recv_ops in 0u32..50_000u32,
        local_writes in 0u64..50_000u64,
        method in arb_sync_method(),
    ) {
        let topic = Hash::digest(topic_seed);
        let peer = SecretKey::from_bytes(&peer_seed).public();

        // Fresh Initiator has empty history and treats every peer as unbootstrapped.
        let fresh = Initiator::new();
        prop_assert!(fresh.history().is_empty());
        let unbootstrapped = fresh.estimate(topic, peer, chains, completed_ms);
        prop_assert!(!unbootstrapped.is_bootstrapped());
        prop_assert_eq!(unbootstrapped.chains, chains);
        prop_assert_eq!(unbootstrapped.choose(), SyncMethod::Log);

        // Seed history with a completed session derived from Outcome::completed_session.
        let outcome = Outcome {
            method,
            received: Tally::default(),
            metrics: LogSyncMetrics {
                sent_operations: sent_ops,
                received_operations: recv_ops,
                ..LogSyncMetrics::default()
            },
        };
        let mut history = SyncHistory::new();
        history.complete(
            topic.as_bytes(),
            peer.as_bytes(),
            outcome.completed_session(completed_ms),
        );

        let mut initiator = Initiator::from_history(history);
        let now_ms = completed_ms.saturating_add(delta_ms);
        let est_before = initiator.estimate(topic, peer, chains, now_ms);
        prop_assert!(est_before.is_bootstrapped());
        prop_assert_eq!(est_before.last_completed_sync_ms, Some(completed_ms));

        initiator.note_local_writes(topic, local_writes);
        let est_after = initiator.estimate(topic, peer, chains, now_ms);
        prop_assert!(est_after.is_bootstrapped());
        prop_assert!(
            est_after.difference >= est_before.difference,
            "local writes must not decrease estimated difference"
        );

        let Ok(bytes) = initiator.history().to_bytes() else {
            return Err(TestCaseError::fail("SyncHistory::to_bytes failed"));
        };
        let Ok(restored_history) = SyncHistory::from_bytes(&bytes) else {
            return Err(TestCaseError::fail("SyncHistory::from_bytes failed"));
        };
        let restored = Initiator::from_history(restored_history);
        prop_assert_eq!(restored, initiator);
    }

    #[test]
    fn sync_error_display_formatting_and_variant_invariants(
        secs in 0u64..86_400u64,
        msg in "[a-zA-Z0-9 _:-]{1,32}",
        requested in arb_sync_method(),
        answered in arb_sync_method(),
    ) {
        let variants: Vec<SyncError> = vec![
            SyncError::Timeout(Duration::from_secs(secs)),
            SyncError::Connect(msg.clone()),
            SyncError::Stream(msg.clone()),
            SyncError::Frame(msg.clone()),
            SyncError::Refused(requested),
            SyncError::PullRefused,
            SyncError::Mismatch { requested, answered },
            SyncError::Range(msg.clone()),
            SyncError::Store(msg.clone()),
            SyncError::LogSync(msg.clone()),
        ];

        for err in &variants {
            let disp = err.to_string();
            let dbg = format!("{err:?}");
            prop_assert!(!disp.is_empty());
            prop_assert!(!dbg.is_empty());
        }

        prop_assert!(variants[1].to_string().contains(&msg));
        prop_assert!(variants[2].to_string().contains(&msg));
        prop_assert!(variants[3].to_string().contains(&msg));
        prop_assert!(variants[7].to_string().contains(&msg));
        prop_assert!(variants[8].to_string().contains(&msg));
        prop_assert!(variants[9].to_string().contains(&msg));
        prop_assert!(variants[5].to_string().contains("pull policy"));
    }
}
