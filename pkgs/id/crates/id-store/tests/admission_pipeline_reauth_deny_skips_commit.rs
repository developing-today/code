//! Reauthorization denial commit-skip oracle for `AdmissionPipeline::run` (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/pipeline/oracle";
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: &[u8]) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
    fn policy_epoch(&self) -> u64 {
        1
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct DenyReauth;
impl Reauthorizer for DenyReauth {
    fn policy_epoch(&self) -> u64 {
        7
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Err(AdmissionRejection::Policy {
            problem: "revoked before commit".to_owned(),
        })
    }
}

#[test]
fn reauthorization_denial_prevents_commit_side_effects() {
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(DenyReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let alice = key(11);
    let c = ctx("alice");
    let commits = Arc::new(AtomicUsize::new(0));
    let env = carrier("alice", &alice, b"payload-1");
    let res = pipeline.run(op("op-reauth-deny"), &env, &c, |_c| {
        commits.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    let err = res.unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
}
