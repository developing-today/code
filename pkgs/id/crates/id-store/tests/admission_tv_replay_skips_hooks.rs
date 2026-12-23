//! Exact replay idempotency oracle for `AdmissionPipeline::run_transport_verified` (#10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionClaims, AdmissionPipeline, Annotation, CommitInput, FileOperationLedger,
    FileOutboxJournal, HookId, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, OutboxEvent, OutboxHook, PipelineOutcome, PrepareDecision, PrepareHook,
    PrepareInput, Reauthorizer,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/bridge-batch";
const TENANT_A: &str = "tenant-a";

#[allow(dead_code)]
fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[allow(dead_code)]
fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

#[allow(dead_code)]
fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

#[allow(dead_code)]
fn bridge_claims() -> AdmissionClaims {
    AdmissionClaims::bridge(
        "peer-alpha",
        TENANT_A,
        "ws",
        Some([7u8; 32]),
        vec![[9u8; 32], [3u8; 32], [9u8; 32]],
    )
    .unwrap()
}

#[allow(dead_code)]
fn tv_gate() -> AdmissionGate {
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    )
}

#[allow(dead_code)]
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

#[allow(dead_code)]
fn memory_pipeline(reauth: Arc<dyn Reauthorizer>) -> AdmissionPipeline {
    AdmissionPipeline::new(
        tv_gate(),
        reauth,
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    )
}

struct CountingPrepare {
    id: HookId,
    calls: Arc<Mutex<usize>>,
}

impl PrepareHook for CountingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/replay"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        *self.calls.lock().unwrap() += 1;
        PrepareDecision::Proceed
    }
}

struct CountingOutbox {
    id: HookId,
    calls: Arc<Mutex<usize>>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        *self.calls.lock().unwrap() += 1;
        Ok(())
    }
}

#[test]
fn tv_exact_replay_returns_already_committed_and_skips_hooks() {
    let prep_calls = Arc::new(Mutex::new(0usize));
    let out_calls = Arc::new(Mutex::new(0usize));
    let commit_calls = Arc::new(Mutex::new(0usize));

    let mut pipeline = memory_pipeline(Arc::new(AllowReauth));
    pipeline.register_prepare(Arc::new(CountingPrepare {
        id: HookId::new("p").unwrap(),
        calls: Arc::clone(&prep_calls),
    }));
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("o").unwrap(),
        calls: Arc::clone(&out_calls),
    }));

    let op_id = OperationId::new("op-tv-replay").unwrap();
    let env = carrier(DOMAIN, "peer-alpha", &key(11), TENANT_A, b"tv-rep".to_vec());

    let c1 = Arc::clone(&commit_calls);
    let first = pipeline
        .run_transport_verified(
            op_id.clone(),
            &env,
            &ctx("peer-alpha", TENANT_A),
            bridge_claims(),
            |_r, _c, _cl| Ok(()),
            move |_input: &CommitInput<'_>| {
                *c1.lock().unwrap() += 1;
                Ok(())
            },
        )
        .unwrap();
    assert!(matches!(first, PipelineOutcome::Committed { .. }));

    let c2 = Arc::clone(&commit_calls);
    let second = pipeline
        .run_transport_verified(
            op_id,
            &env,
            &ctx("peer-alpha", TENANT_A),
            bridge_claims(),
            |_r, _c, _cl| Ok(()),
            move |_input: &CommitInput<'_>| {
                *c2.lock().unwrap() += 1;
                Ok(())
            },
        )
        .unwrap();
    assert!(matches!(second, PipelineOutcome::AlreadyCommitted { .. }));
    assert_eq!(*prep_calls.lock().unwrap(), 1);
    assert_eq!(*commit_calls.lock().unwrap(), 1);
    assert_eq!(*out_calls.lock().unwrap(), 1);
}
