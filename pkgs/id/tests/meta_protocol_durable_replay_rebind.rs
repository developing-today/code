//! Durable cross-restart replay and rebind oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{OperationId, Reauthorizer};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        6
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

#[test]
fn durable_meta_protocol_replays_and_refuses_rebind_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let env1 = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let env2 = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::Get {
            filename: "notes.md".to_string(),
        })
        .unwrap(),
    );
    let op_id = OperationId::new("meta-dur-op-1").unwrap();
    let commits = AtomicUsize::new(0);

    let first_receipt = {
        let admission = MetaProtocolAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        let outcome = admission
            .admit_request(op_id.clone(), &env1, &ctx("alice"), |req| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(matches!(req, MetaRequest::List))
            })
            .unwrap();
        let MetaProtocolAdmissionOutcome::Committed {
            receipt,
            policy_epoch,
            result,
            ..
        } = outcome
        else {
            panic!("expected Committed on first durable run");
        };
        assert_eq!(policy_epoch, 6);
        assert!(result);
        receipt
    };
    assert_eq!(commits.load(Ordering::SeqCst), 1);

    // Fresh adapter instance after restart replays as AlreadyCommitted and rejects rebind.
    {
        let restarted = MetaProtocolAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        let replayed = restarted
            .admit_request(op_id.clone(), &env1, &ctx("alice"), |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(false)
            })
            .unwrap();
        let MetaProtocolAdmissionOutcome::AlreadyCommitted { receipt } = replayed else {
            panic!("expected AlreadyCommitted after restart");
        };
        assert_eq!(receipt.envelope_id(), first_receipt.envelope_id());
        assert_eq!(commits.load(Ordering::SeqCst), 1);

        let err = restarted
            .admit_request(op_id, &env2, &ctx("alice"), |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.stage(), "replay");
        assert_eq!(err.class(), "replay");
        assert_eq!(commits.load(Ordering::SeqCst), 1);
    }
}
