//! Property-based integration tests for `id_sync::admission` carrier gate
//! and Bridge batch admission boundary invariants (Refs #10192).

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, Reauthorizer,
};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::bridge::VerifiedBridgeBatchReceipt;
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use p2panda_core::SigningKey;
use proptest::prelude::*;

struct AlwaysAllowReauthorizer;

impl Reauthorizer for AlwaysAllowReauthorizer {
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

fn build_sync_admission() -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysAllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, Arc::new(Mutex::new(RevocationRegistry::new())))
}

fn make_envelope(domain: String, key: [u8; 32], payload: Vec<u8>) -> Result<Envelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload)
        .map_err(|err| TestCaseError::fail(format!("payload id error: {err:?}")))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("payload length overflow: {err}")))?;
    let body = Body {
        domain,
        context: "tenant-proptest".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "peer-proptest".to_owned(),
        key,
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    Ok(Envelope {
        body,
        payload,
        signature: [0_u8; 64],
    })
}

proptest! {
    #[test]
    fn admission_domain_constants_are_distinct_and_namespaced(_seed in any::<u8>()) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
        prop_assert!(SYNC_DOMAIN.starts_with("id/"));
        prop_assert!(BRIDGE_ADMISSION_DOMAIN.starts_with("id/"));
    }

    #[test]
    fn bridge_batch_admission_memory_preserves_binding_and_allows_default_topics(
        binding_id in "[a-zA-Z0-9._:/-]{1,48}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id.clone(), revocations);
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        prop_assert!(admission.allows_topic("ws"));
        prop_assert!(admission.allows_topic("http/pull"));
        prop_assert!(admission.allows_topic("http/log"));
        let debug_repr = format!("{admission:?}");
        prop_assert!(debug_repr.contains("BridgeBatchAdmission"));
        prop_assert!(debug_repr.contains(&binding_id));
    }

    #[test]
    fn bridge_batch_admission_rejects_arbitrary_non_default_topics(
        binding_id in "[a-z0-9_-]{1,24}",
        topic in "[a-z0-9/_-]{0,32}",
    ) {
        prop_assume!(topic != "ws" && topic != "http/pull" && topic != "http/log");
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id, revocations);
        prop_assert!(!admission.allows_topic(&topic));
    }

    #[test]
    fn bridge_batch_admission_rejects_binding_mismatch_or_tampered_wire_batch(
        expected_binding in "[a-z0-9_-]{1,20}",
        other_binding in "[a-z0-9_-]{1,20}",
        wire_batch in prop::collection::vec(any::<u8>(), 1..64),
        now_ms in any::<u64>(),
    ) {
        prop_assume!(expected_binding != other_binding);
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("event store open failed: {err:?}")))?;
        let admission = BridgeBatchAdmission::memory(
            expected_binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &other_binding,
            "peer-proptest",
            "http/pull",
            &wire_batch,
        );
        let res = admission.admit(
            &mut store,
            &receipt,
            &other_binding,
            "http/pull",
            &wire_batch,
            now_ms,
        );
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));

        let mut tampered = wire_batch.clone();
        tampered[0] ^= 0xff;
        let bound_receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &expected_binding,
            "peer-proptest",
            "http/pull",
            &wire_batch,
        );
        let tampered_res = admission.admit(
            &mut store,
            &bound_receipt,
            &expected_binding,
            "http/pull",
            &tampered,
            now_ms,
        );
        prop_assert!(matches!(
            tampered_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));
    }

    #[test]
    fn sync_admission_rejects_non_sync_domains_at_carrier_gate(
        domain in "[a-z0-9/_-]{1,32}",
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
        now_ms in any::<u64>(),
    ) {
        prop_assume!(domain != SYNC_DOMAIN);
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("event store open failed: {err:?}")))?;
        let admission = build_sync_admission();
        let peer = SigningKey::from_bytes(&key_seed);
        let envelope = make_envelope(domain, *peer.verifying_key().as_bytes(), payload)?;
        let context = AdmissionContext::new("peer-proptest", "tenant-proptest", "admission:write")
            .map_err(|err| TestCaseError::fail(format!("context failed: {err:?}")))?;
        let op_id = OperationId::new("sync:proptest:domain".to_owned())
            .map_err(|err| TestCaseError::fail(format!("op id failed: {err:?}")))?;

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "domain", .. }
            )))
        ));
        prop_assert!(!format!("{admission:?}").is_empty());
    }

    #[test]
    fn sync_admission_rejects_undecodable_payload_in_sync_domain(
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..24),
        now_ms in any::<u64>(),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("event store open failed: {err:?}")))?;
        let admission = build_sync_admission();
        let _pipeline_ref = admission.pipeline();
        let peer = SigningKey::from_bytes(&key_seed);
        let envelope = make_envelope(
            SYNC_DOMAIN.to_owned(),
            *peer.verifying_key().as_bytes(),
            payload,
        )?;
        let context = AdmissionContext::new("peer-proptest", "tenant-proptest", "admission:write")
            .map_err(|err| TestCaseError::fail(format!("context failed: {err:?}")))?;
        let op_id = OperationId::new("sync:proptest:payload".to_owned())
            .map_err(|err| TestCaseError::fail(format!("op id failed: {err:?}")))?;

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "payload", .. }
            )))
        ));
    }
}
