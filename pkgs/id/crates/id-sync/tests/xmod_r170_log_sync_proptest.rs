//! Property-based tests for `id_sync::log_sync` (`Outcome::completed_session`,
//! `Initiator` history and local-write estimation, `SyncError` formatting,
//! `SyncAdmissionConfig` debug redaction, `Tally`, and ALPN/deadline constants).
//!
//! Refs #179, #4406, #1537.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::sync_history::SyncHistory;
use id_core::sync_method::SyncMethod;
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, Reauthorizer,
};
use id_sync::admission::{SYNC_DOMAIN, SyncAdmission};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use id_sync::log_sync::{
    Initiator, Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncAdmissionConfig, SyncError,
    Tally,
};
use iroh_base::SecretKey;
use p2panda_core::Hash;
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

#[derive(Debug)]
struct AllowAllReauthorizer;

impl Reauthorizer for AllowAllReauthorizer {
    fn policy_epoch(&self) -> u64 {
        0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn arb_method() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

proptest! {
    #[test]
    fn outcome_completed_session_preserves_counts_method_and_timestamp(
        method in arb_method(),
        sent in any::<u32>(),
        received in any::<u32>(),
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
                sent_operations: sent,
                received_operations: received,
                ..LogSyncMetrics::default()
            },
        };
        let session = outcome.completed_session(completed_ms);
        prop_assert_eq!(session.completed_ms, completed_ms);
        prop_assert_eq!(session.method, method);
        prop_assert_eq!(session.sent, u64::from(sent));
        prop_assert_eq!(session.received, u64::from(received));
    }

    #[test]
    fn initiator_history_and_estimate_match_underlying_sync_history(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        chains in 0_u64..1_000_u64,
        now_ms in 0_u64..1_000_000_u64,
        writes_a in 0_u64..500_u64,
        writes_b in 0_u64..500_u64,
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let peer = SecretKey::from_bytes(&peer_seed).public();

        let mut init = Initiator::new();
        let mut expected = SyncHistory::default();

        prop_assert_eq!(init.history(), &expected);
        prop_assert_eq!(
            init.estimate(topic, peer, chains, now_ms),
            expected.estimate(topic.as_bytes(), peer.as_bytes(), chains, now_ms)
        );

        init.note_local_writes(topic, writes_a);
        init.note_local_writes(topic, writes_b);
        expected.note_local_writes(topic.as_bytes(), writes_a);
        expected.note_local_writes(topic.as_bytes(), writes_b);

        prop_assert_eq!(init.history(), &expected);
        prop_assert_eq!(
            init.estimate(topic, peer, chains, now_ms),
            expected.estimate(topic.as_bytes(), peer.as_bytes(), chains, now_ms)
        );

        let resumed = Initiator::from_history(expected.clone());
        prop_assert_eq!(resumed.history(), &expected);
    }

    #[test]
    fn sync_error_display_messages_include_diagnostic_context(
        secs in 1_u64..3_600_u64,
        detail in "[a-zA-Z0-9 _:-]{1,32}",
        req in arb_method(),
        ans in arb_method(),
    ) {
        let timeout_msg = SyncError::Timeout(Duration::from_secs(secs)).to_string();
        prop_assert!(timeout_msg.contains("did not finish"));

        let connect_msg = SyncError::Connect(detail.clone()).to_string();
        prop_assert!(connect_msg.contains(&detail));

        let stream_msg = SyncError::Stream(detail.clone()).to_string();
        prop_assert!(stream_msg.contains(&detail));

        let frame_msg = SyncError::Frame(detail.clone()).to_string();
        prop_assert!(frame_msg.contains(&detail));

        let range_msg = SyncError::Range(detail.clone()).to_string();
        prop_assert!(range_msg.contains(&detail));

        let store_msg = SyncError::Store(detail.clone()).to_string();
        prop_assert!(store_msg.contains(&detail));

        let log_msg = SyncError::LogSync(detail.clone()).to_string();
        prop_assert!(log_msg.contains(&detail));

        let refused_msg = SyncError::Refused(req).to_string();
        prop_assert!(refused_msg.contains("refused"));

        let pull_msg = SyncError::PullRefused.to_string();
        prop_assert!(pull_msg.contains("pull policy"));

        let mismatch_msg = SyncError::Mismatch {
            requested: req,
            answered: ans,
        }
        .to_string();
        prop_assert!(mismatch_msg.contains("answered"));
    }

    #[test]
    fn sync_admission_config_debug_shows_principal_and_scope_only(
        principal in "[a-z0-9._-]{2,24}",
        scope in "[a-z0-9._-]{2,24}",
        seed in any::<[u8; 32]>(),
    ) {
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(AllowAllReauthorizer),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let admission = Arc::new(SyncAdmission::new(
            pipeline,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        ));
        let local_ctx = AdmissionContext::new(principal.clone(), scope.clone(), "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new failed: {err:?}")))?;
        let resolver_ctx = local_ctx.clone();
        let cfg = SyncAdmissionConfig::new(
            admission,
            SigningKey::from_bytes(&seed),
            local_ctx,
            Arc::new(move |_peer, _topic| Ok(resolver_ctx.clone())),
        );
        let dbg = format!("{cfg:?}");
        prop_assert!(dbg.contains("SyncAdmissionConfig"));
        prop_assert!(dbg.contains(&principal));
        prop_assert!(dbg.contains(&scope));
    }

    #[test]
    fn tally_fields_clone_and_compare_cleanly(
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let zero = Tally::default();
        prop_assert_eq!(zero.accepted, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.held, 0);
        prop_assert_eq!(zero.refused, 0);
        prop_assert_eq!(zero.forks, 0);
        prop_assert_eq!(zero.voided, 0);

        let t = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        let cloned = t;
        prop_assert_eq!(t, cloned);
    }
}

#[test]
fn log_sync_alpns_and_deadline_match_contract() {
    assert_eq!(SYNC_ALPN, b"/id-sync/1");
    assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));
}
