//! Property-based tests for `id_sync::protocol::MetaProtocolAdmission`
//! (pre-pipeline domain separation, postcard payload validation, and reserved
//! archive-reference tag key refusal without invoking commit).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};
use id_sync::protocol::{META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaRequest};
use proptest::prelude::*;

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

fn make_admission() -> MetaProtocolAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowAllReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    MetaProtocolAdmission::new(pipeline)
}

fn make_carrier(domain: &str, payload: Vec<u8>) -> Envelope {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let body = Body {
        domain: domain.to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: [1_u8; 32],
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    };
    Envelope {
        body,
        payload,
        signature: [0_u8; 64],
    }
}

fn test_context() -> AdmissionContext {
    AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap()
}

proptest! {
    #[test]
    fn admit_request_rejects_wrong_domain_before_commit(
        domain in "[a-z0-9/_-]{1,32}".prop_filter(
            "must not be META_PROTOCOL_DOMAIN",
            |d| d != META_PROTOCOL_DOMAIN,
        ),
        op_suffix in "[a-z0-9]{1,12}",
    ) {
        let admission = make_admission();
        let payload = postcard::to_allocvec(&MetaRequest::List).unwrap();
        let carrier = make_carrier(&domain, payload);
        let op_id = OperationId::new(format!("op-domain-{op_suffix}")).unwrap();
        let ctx = test_context();

        let mut committed = false;
        let res = admission.admit_request(op_id, &carrier, &ctx, |_req| {
            committed = true;
            Ok(())
        });

        prop_assert!(!committed);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "domain", .. }
            )))
        ), "expected Malformed domain gate rejection");
    }

    #[test]
    fn admit_request_rejects_reserved_archive_tag_keys_before_commit(
        reserved_idx in 0_usize..3,
        subject in prop::collection::vec(any::<u8>(), 1..=24),
        value in proptest::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
        op_suffix in "[a-z0-9]{1,12}",
    ) {
        let reserved_keys: [&[u8]; 3] = [
            b"archive.rename",
            b"archive.replace",
            b"archive.owner",
        ];
        let req = MetaRequest::SetTag {
            subject,
            key: reserved_keys[reserved_idx].to_vec(),
            value,
        };
        let payload = postcard::to_allocvec(&req).unwrap();
        let carrier = make_carrier(META_PROTOCOL_DOMAIN, payload);
        let admission = make_admission();
        let op_id = OperationId::new(format!("op-archive-{op_suffix}")).unwrap();
        let ctx = test_context();

        let mut committed = false;
        let res = admission.admit_request(op_id, &carrier, &ctx, |_req| {
            committed = true;
            Ok(())
        });

        prop_assert!(!committed);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ), "expected Policy gate rejection");
    }
}

#[test]
fn admit_request_rejects_undecodable_postcard_payload_before_commit() {
    assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");

    let admission = make_admission();
    let carrier = make_carrier(META_PROTOCOL_DOMAIN, vec![0xFF, 0xFF, 0xFF, 0xFF]);
    let op_id = OperationId::new("op-bad-payload").unwrap();
    let ctx = test_context();

    let mut committed = false;
    let res = admission.admit_request(op_id, &carrier, &ctx, |_req| {
        committed = true;
        Ok(())
    });

    assert!(!committed);
    assert!(matches!(
        res,
        Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "payload",
                ..
            }
        )))
    ));
    assert!(format!("{admission:?}").contains("MetaProtocolAdmission"));
}
