#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::admission`
//! (`SyncAdmission` carrier/revocation gates and `BridgeBatchAdmission` allowlists, Refs #10192).

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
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

fn make_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn make_chain_event(seed: u8) -> Option<Event> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let ext = ChainExt {
        kind: "message".to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    sign(&key, 0, None, None, ext).ok()
}

fn make_envelope(
    domain: &str,
    signer_id: &str,
    key: [u8; 32],
    payload: Vec<u8>,
) -> Option<Envelope> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).ok()?;
    let payload_length = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    let body = Body {
        domain: domain.to_owned(),
        context: "tenant-proptest".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key,
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    Some(Envelope {
        body,
        payload,
        signature: [0u8; 64],
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn bridge_batch_admission_preserves_binding_and_exact_topic_allowlist(
        binding_id in "[a-z0-9/_:-]{1,32}",
        topic in "[a-z0-9/_:-]{0,24}",
    ) {
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        let admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(admission.allows_topic(&topic), expected_allowed);
        let debug_repr = format!("{admission:?}");
        prop_assert!(debug_repr.contains("BridgeBatchAdmission"));
        prop_assert!(debug_repr.contains(&binding_id));
    }

    #[test]
    fn sync_admission_refuses_non_sync_domains_lock_free(
        domain in "[a-z/_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..48),
        now_ms in 0u64..10_000,
    ) {
        prop_assume!(domain != SYNC_DOMAIN);
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "failed to open event store");
            return Ok(());
        };
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = make_sync_admission(revocations.clone());
        let Some(envelope) = make_envelope(&domain, "peer-a", [7u8; 32], payload) else {
            prop_assert!(false, "failed to construct envelope");
            return Ok(());
        };
        let Ok(context) = AdmissionContext::new("peer-a", "tenant-proptest", "admission:write") else {
            prop_assert!(false, "failed to construct context");
            return Ok(());
        };
        let Ok(op_id) = OperationId::new("op-bad-domain") else {
            prop_assert!(false, "failed to construct op_id");
            return Ok(());
        };

        // Holding the revocation lock proves carrier domain rejection is lock-free.
        let _guard = revocations.lock();
        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
    }

    #[test]
    fn sync_admission_refuses_non_chain_payload_lock_free(
        payload in prop::collection::vec(any::<u8>(), 0..32),
        now_ms in 0u64..10_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "failed to open event store");
            return Ok(());
        };
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = make_sync_admission(revocations.clone());
        let Some(envelope) = make_envelope(SYNC_DOMAIN, "peer-a", [8u8; 32], payload) else {
            prop_assert!(false, "failed to construct envelope");
            return Ok(());
        };
        let Ok(context) = AdmissionContext::new("peer-a", "tenant-proptest", "admission:write") else {
            prop_assert!(false, "failed to construct context");
            return Ok(());
        };
        let Ok(op_id) = OperationId::new("op-bad-payload") else {
            prop_assert!(false, "failed to construct op_id");
            return Ok(());
        };

        // Holding the revocation lock proves carrier decode rejection is lock-free.
        let _guard = revocations.lock();
        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
    }

    #[test]
    fn sync_admission_blocks_revoked_envelope_key_and_disabled_peer(
        seed in 1u8..=250,
        effective_from in 10u64..1_000,
        offset in 0u64..500,
    ) {
        let Some(event) = make_chain_event(seed) else {
            prop_assert!(false, "failed to sign chain event");
            return Ok(());
        };
        let key = SigningKey::from_bytes(&[seed; 32]);
        let key_bytes = *key.verifying_key().as_bytes();
        let Some(envelope) = make_envelope(SYNC_DOMAIN, "peer-x", key_bytes, event.bytes) else {
            prop_assert!(false, "failed to construct envelope");
            return Ok(());
        };
        let Ok(context) = AdmissionContext::new("peer-x", "tenant-proptest", "admission:write") else {
            prop_assert!(false, "failed to construct context");
            return Ok(());
        };
        let now_ms = effective_from.saturating_add(offset);

        // Case 1: Revoked envelope key.
        let Ok(dir1) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(mut store1) = EventStore::open(dir1.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "failed to open event store");
            return Ok(());
        };
        let mut reg1 = RevocationRegistry::new();
        let applied = reg1.apply_revocation(RevocationRecord {
                record_id: "rev-key".to_owned(),
                subject: RevocationSubject::Key(key_bytes),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            }).is_ok();
            prop_assert!(applied);
        let adm1 = make_sync_admission(Arc::new(Mutex::new(reg1)));
        let Ok(op1) = OperationId::new("op-rev-key") else {
            prop_assert!(false, "failed to construct op_id");
            return Ok(());
        };
        let res1 = adm1.admit(&mut store1, op1, &envelope, &context, now_ms);
        let res1_is_policy = matches!(res1, Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. })));
        prop_assert!(res1_is_policy);

        // Case 2: Disabled presenting peer.
        let Ok(dir2) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(mut store2) = EventStore::open(dir2.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "failed to open event store");
            return Ok(());
        };
        let mut reg2 = RevocationRegistry::new();
        let applied = reg2.apply_revocation(RevocationRecord {
                record_id: "dis-peer".to_owned(),
                subject: RevocationSubject::Peer("peer-x".to_owned()),
                effective_from,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            }).is_ok();
            prop_assert!(applied);
        let adm2 = make_sync_admission(Arc::new(Mutex::new(reg2)));
        let Ok(op2) = OperationId::new("op-dis-peer") else {
            prop_assert!(false, "failed to construct op_id");
            return Ok(());
        };
        let res2 = adm2.admit(&mut store2, op2, &envelope, &context, now_ms);
        let res2_is_policy = matches!(res2, Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. })));
        prop_assert!(res2_is_policy);
    }

    #[test]
    fn sync_admission_blocks_revoked_author_relayed_by_clean_peer(
        author_seed in 1u8..=120,
        relay_seed in 121u8..=240,
        effective_from in 10u64..1_000,
        offset in 0u64..500,
    ) {
        let Some(event) = make_chain_event(author_seed) else {
            prop_assert!(false, "failed to sign chain event");
            return Ok(());
        };
        let author_key = SigningKey::from_bytes(&[author_seed; 32]);
        let relay_key = SigningKey::from_bytes(&[relay_seed; 32]);
        let author_bytes = *author_key.verifying_key().as_bytes();
        let relay_bytes = *relay_key.verifying_key().as_bytes();

        let Some(envelope) = make_envelope(SYNC_DOMAIN, "clean-relay", relay_bytes, event.bytes) else {
            prop_assert!(false, "failed to construct envelope");
            return Ok(());
        };
        let Ok(context) = AdmissionContext::new("clean-relay", "tenant-proptest", "admission:write") else {
            prop_assert!(false, "failed to construct context");
            return Ok(());
        };
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "failed to open event store");
            return Ok(());
        };

        let mut registry = RevocationRegistry::new();
        let applied = registry.apply_revocation(RevocationRecord {
                    record_id: "rev-author".to_owned(),
                    subject: RevocationSubject::Key(author_bytes),
                    effective_from,
                    effective_until: None,
                    reason: RevocationReason::KeyCompromise,
                    recorded_at: 0,
                }).is_ok();
            prop_assert!(applied);
        let admission = make_sync_admission(Arc::new(Mutex::new(registry)));
        let Ok(op_id) = OperationId::new("op-rev-author") else {
            prop_assert!(false, "failed to construct op_id");
            return Ok(());
        };
        let now_ms = effective_from.saturating_add(offset);
        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        let res_is_policy = matches!(res, Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. })));
        prop_assert!(res_is_policy);
    }
}
