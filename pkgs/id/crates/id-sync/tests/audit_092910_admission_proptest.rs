//! Property-based tests for `id_sync::admission` carrier gate and Bridge
//! batch admission invariants (Run 77 audit, seed `de3e5234e7e2bda1`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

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
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::bridge::VerifiedBridgeBatchReceipt;
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

struct TestAllowReauthorizer;

impl Reauthorizer for TestAllowReauthorizer {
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

fn make_sync_admission() -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(TestAllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, Arc::new(Mutex::new(RevocationRegistry::new())))
}

fn make_envelope(domain: String, payload: Vec<u8>, key: [u8; 32]) -> Envelope {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let payload_length = u64::try_from(payload.len()).unwrap();
    Envelope {
        body: Body {
            domain,
            context: "tenant-a".to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_owned(),
            key,
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length,
        },
        payload,
        signature: [0_u8; 64],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_bridge_batch_admission_binding_and_allowed_topics(
        binding_id in "[a-zA-Z0-9._-]{1,32}",
        arbitrary_topic in "[a-zA-Z0-9/_-]{0,32}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        prop_assert_eq!(mem.binding_id(), binding_id.as_str());
        prop_assert!(mem.allows_topic("ws"));
        prop_assert!(mem.allows_topic("http/pull"));
        prop_assert!(mem.allows_topic("http/log"));

        let expected = matches!(arbitrary_topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(mem.allows_topic(&arbitrary_topic), expected);

        let dir = tempfile::tempdir().unwrap();
        let durable = BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), revocations);
        prop_assert_eq!(durable.binding_id(), binding_id.as_str());
        prop_assert_eq!(durable.allows_topic(&arbitrary_topic), expected);
    }

    #[test]
    fn prop_sync_admission_refuses_foreign_carrier_domain(
        domain in "[a-z0-9/_-]{1,24}".prop_filter("must not equal SYNC_DOMAIN", |d| d != SYNC_DOMAIN),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        key in any::<[u8; 32]>(),
        now_ms in any::<u64>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let admission = make_sync_admission();
        let envelope = make_envelope(domain, payload, key);
        let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
        let op_id = OperationId::new("sync:foreign-domain").unwrap();

        let err = admission
            .admit(&mut store, op_id, &envelope, &ctx, now_ms)
            .unwrap_err();
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn prop_sync_admission_refuses_malformed_chain_payload(
        payload in prop::collection::vec(any::<u8>(), 0..96),
        key in any::<[u8; 32]>(),
        now_ms in any::<u64>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let admission = make_sync_admission();
        let envelope = make_envelope(SYNC_DOMAIN.to_owned(), payload, key);
        let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
        let op_id = OperationId::new("sync:malformed-payload").unwrap();

        let err = admission
            .admit(&mut store, op_id, &envelope, &ctx, now_ms)
            .unwrap_err();
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn prop_bridge_admission_refuses_mismatched_binding_or_disallowed_topic(
        expected_binding in "[a-z0-9-]{1,16}",
        other_binding in "[a-z0-9-]{1,16}",
        bad_topic in "[a-z0-9/_-]{1,16}".prop_filter("disallowed topic", |t| !matches!(t.as_str(), "ws" | "http/pull" | "http/log")),
        wire in prop::collection::vec(any::<u8>(), 0..64),
        now_ms in any::<u64>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let admission = BridgeBatchAdmission::memory(
            expected_binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );

        let bad_topic_receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &expected_binding,
            "peer-1",
            &bad_topic,
            &wire,
        );
        let err = admission
            .admit(&mut store, &bad_topic_receipt, &expected_binding, &bad_topic, &wire, now_ms)
            .unwrap_err();
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");

        if other_binding != expected_binding {
            let bad_binding_receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
                &other_binding,
                "peer-1",
                "ws",
                &wire,
            );
            let err2 = admission
                .admit(&mut store, &bad_binding_receipt, &other_binding, "ws", &wire, now_ms)
                .unwrap_err();
            prop_assert_eq!(err2.stage(), "gate");
            prop_assert_eq!(err2.class(), "policy");
        }
    }
}
