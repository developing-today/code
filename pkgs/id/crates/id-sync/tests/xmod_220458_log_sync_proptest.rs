//! Complementary property-based integration tests for `id_sync::log_sync`
//! (Refs #4406, Refs #179, Refs #1537).
//!
//! Exercises public invariants not covered by existing `log_sync` suites:
//! - `SyncAdmissionConfig::new` + `Clone` + `Debug` formatting surfaces
//!   `local_principal` and `tenant_scope` while redacting raw signing-key bytes.
//! - `SyncAdmissionContextResolver` blanket closure implementation and
//!   `Arc<dyn SyncAdmissionContextResolver>` dispatch enforce exact `(peer, topic)`
//!   matching and error propagation.
//! - `Initiator` multi-topic and multi-peer isolation, `choose(&estimate)`
//!   bootstrap semantics, and `SyncHistory::to_bytes` / `SyncHistory::from_bytes`
//!   persistence round-trips.
//! - `SyncProtocol::new`, `SyncProtocol::with_admission`, and
//!   `SyncProtocol::new_legacy` construction, `Clone`, and redacted `Debug`.
//! - `Outcome::completed_session` boundary counts (`u32::MIN`, `u32::MAX`,
//!   `completed_ms` extremes) and `SyncError` `std::error::Error` compatibility.

use std::error::Error;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::sync_history::SyncHistory;
use id_core::sync_method::{LogAndRange, LogSyncOnly, SyncMethod, choose};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_events::pull_policy::{PullGate, PullPolicy};
use id_events::world_access::WorldAccess;
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, Reauthorizer,
};
use id_store::store_traits::SharedEventStore;
use id_sync::admission::{SYNC_DOMAIN, SyncAdmission};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use id_sync::log_sync::{
    Initiator, Outcome, SyncAdmissionConfig, SyncAdmissionContextResolver, SyncError, SyncProtocol,
    Tally,
};
use iroh_base::EndpointId;
use p2panda_core::Hash;
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

struct AllowReauthorizer;

impl Reauthorizer for AllowReauthorizer {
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

struct OpenWorldAccess;

impl WorldAccess for OpenWorldAccess {
    fn is_current_member(&self, _world: &str, _requester: &EndpointId) -> bool {
        true
    }

    fn worlds_referencing(&self, _hash: &iroh_blobs::Hash) -> Vec<String> {
        Vec::new()
    }
}

fn endpoint_from_seed(seed: [u8; 32]) -> Result<EndpointId, TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    EndpointId::from_bytes(&key.verifying_key().to_bytes())
        .map_err(|err| TestCaseError::fail(format!("endpoint from seed: {err}")))
}

fn build_admission_config(
    local_seed: [u8; 32],
    principal: &str,
    tenant_scope: &str,
    expected_peer: EndpointId,
    expected_topic: Hash,
) -> Result<SyncAdmissionConfig, TestCaseError> {
    let local_key = SigningKey::from_bytes(&local_seed);
    let mut directory = StaticSignerDirectory::new();
    directory.register(principal, local_key.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        directory,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = Arc::new(SyncAdmission::new(
        pipeline,
        Arc::new(Mutex::new(RevocationRegistry::new())),
    ));
    let local_context = AdmissionContext::new(principal, tenant_scope, "admission:write")
        .map_err(|err| TestCaseError::fail(format!("local_context: {err}")))?;
    let remote_context = local_context.clone();
    let resolver: Arc<dyn SyncAdmissionContextResolver> =
        Arc::new(move |peer: EndpointId, topic: Hash| {
            if peer == expected_peer && topic == expected_topic {
                Ok(remote_context.clone())
            } else {
                Err("peer/topic mismatch".to_owned())
            }
        });
    Ok(SyncAdmissionConfig::new(
        admission,
        local_key,
        local_context,
        resolver,
    ))
}

fn arb_method() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

proptest! {
    #[test]
    fn prop_sync_admission_config_debug_redacts_secret_and_surfaces_scope(
        local_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        topic_bytes in any::<[u8; 32]>(),
        principal in "[a-z][a-z0-9_-]{2,19}",
        tenant_scope in "[a-z][a-z0-9:/_-]{2,28}",
    ) {
        let peer = endpoint_from_seed(peer_seed)?;
        let topic = Hash::from_bytes(topic_bytes);
        let config = build_admission_config(local_seed, &principal, &tenant_scope, peer, topic)?;

        let rendered = format!("{config:?}");
        let cloned_rendered = format!("{:?}", config.clone());
        let raw_key_bytes = format!("{local_seed:?}");

        prop_assert_eq!(&rendered, &cloned_rendered);
        prop_assert!(rendered.contains("SyncAdmissionConfig"));
        prop_assert!(rendered.contains(&principal));
        prop_assert!(rendered.contains(&tenant_scope));
        prop_assert!(rendered.ends_with(".. }"), "expected non-exhaustive Debug ending");
        prop_assert!(!rendered.contains("signing_key"));
        prop_assert!(!rendered.contains(&raw_key_bytes));
    }

    #[test]
    fn prop_sync_admission_context_resolver_closure_and_trait_object_dispatch(
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        topic_a_bytes in any::<[u8; 32]>(),
        topic_b_bytes in any::<[u8; 32]>(),
        principal in "[a-z][a-z0-9_-]{2,15}",
        scope in "[a-z][a-z0-9:/_-]{2,24}",
        err_msg in "[a-z0-9 _-]{3,24}",
    ) {
        let peer_a = endpoint_from_seed(peer_a_seed)?;
        let peer_b = endpoint_from_seed(peer_b_seed)?;
        let topic_a = Hash::from_bytes(topic_a_bytes);
        let topic_b = Hash::from_bytes(topic_b_bytes);

        let ctx = AdmissionContext::new(&principal, &scope, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("context: {err}")))?;
        let ctx_for_closure = ctx.clone();
        let err_for_closure = err_msg.clone();

        let resolver_fn = move |peer: EndpointId, topic: Hash| -> Result<AdmissionContext, String> {
            if peer == peer_a && topic == topic_a {
                Ok(ctx_for_closure.clone())
            } else {
                Err(err_for_closure.clone())
            }
        };

        let trait_obj: Arc<dyn SyncAdmissionContextResolver> = Arc::new(resolver_fn);
        let ok_res = trait_obj.resolve(peer_a, topic_a);
        let Ok(resolved) = ok_res else {
            return Err(TestCaseError::fail("expected matching (peer_a, topic_a) to resolve"));
        };
        prop_assert_eq!(resolved.principal(), principal.as_str());
        prop_assert_eq!(resolved.tenant_scope(), scope.as_str());

        if peer_b != peer_a {
            prop_assert_eq!(trait_obj.resolve(peer_b, topic_a), Err(err_msg.clone()));
        }
        if topic_b != topic_a {
            prop_assert_eq!(trait_obj.resolve(peer_a, topic_b), Err(err_msg));
        }
    }

    #[test]
    fn prop_initiator_multi_topic_and_multi_peer_isolation_and_history_roundtrip(
        topic_a_bytes in any::<[u8; 32]>(),
        topic_b_bytes in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        chains in 1u64..128u64,
        t0 in 1_000u64..100_000u64,
        dt in 0u64..10_000u64,
        writes_a in 1u64..500u64,
    ) {
        prop_assume!(topic_a_bytes != topic_b_bytes);
        let peer_a = endpoint_from_seed(peer_a_seed)?;
        let peer_b = endpoint_from_seed(peer_b_seed)?;
        prop_assume!(peer_a != peer_b);

        let topic_a = Hash::from_bytes(topic_a_bytes);
        let topic_b = Hash::from_bytes(topic_b_bytes);
        let now_ms = t0.saturating_add(dt);

        let mut history = SyncHistory::default();
        let outcome = Outcome {
            method: SyncMethod::Log,
            received: Tally::default(),
            metrics: LogSyncMetrics::default(),
        };
        history.complete(topic_a.as_bytes(), peer_a.as_bytes(), outcome.completed_session(t0));

        let mut init = Initiator::from_history(history);

        // Unbootstrapped pairs remain at None and choose LogSync.
        let est_a_b = init.estimate(topic_a, peer_b, chains, now_ms);
        let est_b_a = init.estimate(topic_b, peer_a, chains, now_ms);
        prop_assert_eq!(est_a_b.last_completed_sync_ms, None);
        prop_assert_eq!(est_b_a.last_completed_sync_ms, None);
        prop_assert_eq!(choose(&est_a_b), SyncMethod::Log);
        prop_assert_eq!(choose(&est_b_a), SyncMethod::Log);

        // Recording local writes on topic_a increases topic_a/peer_a difference
        // without altering topic_b/peer_b.
        let est_a_a_before = init.estimate(topic_a, peer_a, chains, now_ms);
        let est_b_b_before = init.estimate(topic_b, peer_b, chains, now_ms);
        init.note_local_writes(topic_a, writes_a);
        let est_a_a_after = init.estimate(topic_a, peer_a, chains, now_ms);
        let est_b_b_after = init.estimate(topic_b, peer_b, chains, now_ms);

        prop_assert_eq!(est_a_a_after.last_completed_sync_ms, Some(t0));
        prop_assert!(est_a_a_after.difference >= est_a_a_before.difference);
        prop_assert_eq!(est_b_b_after, est_b_b_before);

        // Full bytes persistence round-trip preserves Initiator equality and estimates.
        let encoded = init
            .history()
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("history to_bytes: {err}")))?;
        let decoded = SyncHistory::from_bytes(&encoded)
            .map_err(|err| TestCaseError::fail(format!("history from_bytes: {err}")))?;
        let restored = Initiator::from_history(decoded);

        prop_assert_eq!(&restored, &init);
        prop_assert_eq!(
            restored.estimate(topic_a, peer_a, chains, now_ms),
            est_a_a_after
        );
        prop_assert_eq!(
            restored.estimate(topic_a, peer_b, chains, now_ms),
            est_a_b
        );
        prop_assert_eq!(
            restored.estimate(topic_b, peer_a, chains, now_ms),
            est_b_a
        );
    }

    #[test]
    fn prop_outcome_completed_session_boundary_counts_and_sync_error_std_error(
        method in arb_method(),
        sent_ops in prop_oneof![Just(0u32), Just(u32::MAX), any::<u32>()],
        recv_ops in prop_oneof![Just(0u32), Just(u32::MAX), any::<u32>()],
        completed_ms in prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()],
        detail in "[a-zA-Z0-9 _:-]{1,32}",
    ) {
        let tally = Tally {
            accepted: sent_ops,
            duplicates: recv_ops,
            held: sent_ops.saturating_sub(recv_ops),
            refused: recv_ops.saturating_sub(sent_ops),
            forks: 0,
            voided: 0,
        };
        let outcome = Outcome {
            method,
            received: tally,
            metrics: LogSyncMetrics {
                sent_operations: sent_ops,
                received_operations: recv_ops,
                ..LogSyncMetrics::default()
            },
        };
        prop_assert_eq!(outcome.clone(), outcome.clone());
        prop_assert_eq!(outcome.received, tally);

        let completed = outcome.completed_session(completed_ms);
        prop_assert_eq!(completed.completed_ms, completed_ms);
        prop_assert_eq!(completed.method, method);
        prop_assert_eq!(completed.sent, u64::from(sent_ops));
        prop_assert_eq!(completed.received, u64::from(recv_ops));

        let errs: [SyncError; 4] = [
            SyncError::Timeout(Duration::from_millis(completed_ms % 60_000)),
            SyncError::PullRefused,
            SyncError::Refused(method),
            SyncError::Frame(detail),
        ];
        for err in &errs {
            let dyn_err: &dyn Error = err;
            prop_assert!(dyn_err.source().is_none());
            prop_assert!(!dyn_err.to_string().is_empty());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_sync_protocol_constructors_and_debug_preserve_mode_and_redact_key(
        local_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        topic_bytes in any::<[u8; 32]>(),
        principal in "[a-z][a-z0-9_-]{2,15}",
        tenant_scope in "[a-z][a-z0-9:/_-]{2,24}",
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("open store: {err}")))?;
        let shared = SharedEventStore::new(store);
        let gate = PullGate::new(PullPolicy::Open, "docs", Arc::new(OpenWorldAccess));

        let peer = endpoint_from_seed(peer_seed)?;
        let topic = Hash::from_bytes(topic_bytes);
        let config = Arc::new(build_admission_config(
            local_seed,
            &principal,
            &tenant_scope,
            peer,
            topic,
        )?);

        let proto_new = SyncProtocol::new(shared.clone(), LogSyncOnly, gate.clone(), Arc::clone(&config));
        let proto_new2 = SyncProtocol::new(shared.clone(), LogSyncOnly, gate.clone(), Arc::clone(&config));
        let proto_with = SyncProtocol::with_admission(shared.clone(), LogSyncOnly, gate.clone(), config);
        let proto_legacy = SyncProtocol::new_legacy(shared, LogAndRange, gate);

        let raw_key_bytes = format!("{local_seed:?}");
        let dbg_new = format!("{proto_new:?}");
        let dbg_with = format!("{proto_with:?}");
        let dbg_legacy = format!("{proto_legacy:?}");

        prop_assert!(dbg_new.contains("SyncProtocol"));
        prop_assert!(dbg_new.contains(&principal));
        prop_assert!(!dbg_new.contains(&raw_key_bytes));
        prop_assert!(dbg_with.contains("SyncProtocol"));
        prop_assert!(dbg_with.contains(&tenant_scope));
        prop_assert!(!dbg_with.contains(&raw_key_bytes));
        prop_assert!(dbg_legacy.contains("SyncProtocol"));
        prop_assert!(dbg_legacy.contains("admission: None"));
        prop_assert_eq!(format!("{:?}", proto_new2), dbg_new);
    }
}
