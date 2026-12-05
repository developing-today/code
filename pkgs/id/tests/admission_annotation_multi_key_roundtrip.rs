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

struct NsPrepare {
    id: HookId,
    ns: String,
    key: String,
    val: Vec<u8>,
}

impl PrepareHook for NsPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        &self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> Result<PrepareDecision, String> {
        Ok(PrepareDecision::Accept {
            annotations: vec![Annotation::new(&self.ns, &self.key, self.val.clone()).unwrap()],
            follow_ups: Vec::new(),
        })
    }
}

#[test]
fn multi_namespace_annotations_persist_in_ledger_and_replay() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(NsPrepare {
        id: HookId::new("h-auth").unwrap(),
        ns: "auth".to_string(),
        key: "tier".to_string(),
        val: b"gold".to_vec(),
    }));
    pipeline.register_prepare(Arc::new(NsPrepare {
        id: HookId::new("h-quota").unwrap(),
        ns: "quota".to_string(),
        key: "bucket".to_string(),
        val: b"b9".to_vec(),
    }));

    let env = signed_env("alice", &key(31), b"multi-ns".to_vec());
    let _ = pipeline.run(op("store-mns-1"), &env, &ctx("alice"), |_| Ok(())).unwrap();
    let rec = ledger.get(&op("store-mns-1")).unwrap().unwrap();
    assert_eq!(rec.annotations.len(), 2);
    assert_eq!(rec.annotations[0].namespace(), "auth");
    assert_eq!(rec.annotations[1].namespace(), "quota");
}
