//! Exact-replay hook-skipping oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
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

struct CountReauth(Arc<AtomicUsize>);
impl Reauthorizer for CountReauth {
    fn policy_epoch(&self) -> u64 {
        2
    }
    fn reauthorize(
        &self,
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

struct CountPrepare(HookId, Arc<AtomicUsize>);
impl PrepareHook for CountPrepare {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/cp"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.1.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

struct CountOutbox(HookId, Arc<AtomicUsize>);
impl OutboxHook for CountOutbox {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.1.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn meta_exact_replay_skips_prepare_reauthorize_commit_and_outbox() {
    let prep = Arc::new(AtomicUsize::new(0));
    let reauth = Arc::new(AtomicUsize::new(0));
    let outbox = Arc::new(AtomicUsize::new(0));
    let commits = AtomicUsize::new(0);

    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(CountReauth(reauth.clone())),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(CountPrepare(
        HookId::new("p1").unwrap(),
        prep.clone(),
    )));
    pipeline.register_outbox(Arc::new(CountOutbox(
        HookId::new("o1").unwrap(),
        outbox.clone(),
    )));
    let admission = MetaProtocolAdmission::new(pipeline);

    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let op_id = OperationId::new("mp-rep-skip-1").unwrap();

    assert!(matches!(
        admission
            .admit_request(op_id.clone(), &env, &ctx(), |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap(),
        MetaProtocolAdmissionOutcome::Committed { .. }
    ));

    for _ in 0..3 {
        assert!(matches!(
            admission
                .admit_request(op_id.clone(), &env, &ctx(), |_| {
                    commits.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap(),
            MetaProtocolAdmissionOutcome::AlreadyCommitted { .. }
        ));
    }
    assert_eq!(prep.load(Ordering::SeqCst), 1);
    assert_eq!(reauth.load(Ordering::SeqCst), 1);
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    assert_eq!(outbox.load(Ordering::SeqCst), 1);
}
