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

struct RecordingPrepare {
    id: HookId,
    label: String,
    log: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for RecordingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "order"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> Result<PrepareDecision, String> {
        self.log.lock().unwrap().push(self.label.clone());
        Ok(PrepareDecision::Accept {
            annotations: vec![Annotation::new("order", &self.label, self.label.as_bytes().to_vec()).unwrap()],
            follow_ups: Vec::new(),
        })
    }
}

#[test]
fn four_prepare_hooks_run_in_strict_registration_order() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for idx in 1..=4 {
        let label = format!("p{idx}");
        pipeline.register_prepare(Arc::new(RecordingPrepare {
            id: HookId::new(format!("hook-{label}")).unwrap(),
            label,
            log: log.clone(),
        }));
    }

    let env = signed_env("alice", &key(31), b"order-test".to_vec());
    let out = pipeline.run(op("store-order-1"), &env, &ctx("alice"), |_| Ok(())).unwrap();
    assert_eq!(*log.lock().unwrap(), vec!["p1", "p2", "p3", "p4"]);
    match out {
        PipelineOutcome::Committed { annotations, .. } => {
            let keys: Vec<&str> = annotations.iter().map(Annotation::key).collect();
            assert_eq!(keys, vec!["p1", "p2", "p3", "p4"]);
        }
        other => panic!("expected Committed, got {other:?}"),
    }
}
