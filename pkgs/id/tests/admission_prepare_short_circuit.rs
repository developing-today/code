#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_env(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_string(),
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

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(31).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth(AtomicU64);

impl AllowReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(epoch)))
    }
}

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct StepPrepare {
    id: HookId,
    veto: bool,
    runs: Arc<AtomicUsize>,
}

impl PrepareHook for StepPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "step"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.runs.fetch_add(1, Ordering::SeqCst);
        if self.veto {
            PrepareDecision::Veto {
                reason: "hook-2-veto".to_string(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

#[test]
fn prepare_veto_in_second_hook_short_circuits_third_hook_and_commit() {
    let r1 = Arc::new(AtomicUsize::new(0));
    let r2 = Arc::new(AtomicUsize::new(0));
    let r3 = Arc::new(AtomicUsize::new(0));
    let commits = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(StepPrepare {
        id: HookId::new("h1").unwrap(),
        veto: false,
        runs: r1.clone(),
    }));
    pipeline.register_prepare(Arc::new(StepPrepare {
        id: HookId::new("h2").unwrap(),
        veto: true,
        runs: r2.clone(),
    }));
    pipeline.register_prepare(Arc::new(StepPrepare {
        id: HookId::new("h3").unwrap(),
        veto: false,
        runs: r3.clone(),
    }));

    let env = signed_env("alice", &key(31), b"veto-chain".to_vec());
    let commits_c = commits.clone();
    let res = pipeline.run(op("store-sc-1"), &env, &ctx("alice"), move |_| {
        commits_c.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });

    assert!(res.is_err());
    assert_eq!(r1.load(Ordering::SeqCst), 1);
    assert_eq!(r2.load(Ordering::SeqCst), 1);
    assert_eq!(r3.load(Ordering::SeqCst), 0);
    assert_eq!(commits.load(Ordering::SeqCst), 0);
}
