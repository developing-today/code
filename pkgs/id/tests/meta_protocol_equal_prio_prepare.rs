//! Equal-priority PrepareHook tie-break oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier_full(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    subject: Option<ContentId>,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: TENANT_A.to_string(),
        subject,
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

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    carrier_full(META_PROTOCOL_DOMAIN, signer, k, None, payload)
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

fn gate_with_budget(max_bytes: u64) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]).with_max_payload_bytes(max_bytes),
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
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct EqualPrioPrepare {
    id: HookId,
    ns: &'static str,
    log: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for EqualPrioPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.ns
    }
    fn priority(&self) -> i32 {
        7
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.log.lock().unwrap().push(self.id.as_str().to_string());
        PrepareDecision::Proceed
    }
}

#[test]
fn meta_equal_priority_prepare_hooks_tiebreak_by_hook_id() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(EqualPrioPrepare {
        id: HookId::new("z-hook").unwrap(),
        ns: "ns/z",
        log: log.clone(),
    }));
    pipeline.register_prepare(Arc::new(EqualPrioPrepare {
        id: HookId::new("a-hook").unwrap(),
        ns: "ns/a",
        log: log.clone(),
    }));
    pipeline.register_prepare(Arc::new(EqualPrioPrepare {
        id: HookId::new("m-hook").unwrap(),
        ns: "ns/m",
        log: log.clone(),
    }));
    let admission = MetaProtocolAdmission::new(pipeline);

    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    assert!(matches!(
        admission
            .admit_request(
                OperationId::new("mp-eq-prep").unwrap(),
                &env,
                &ctx(),
                |_| Ok(())
            )
            .unwrap(),
        MetaProtocolAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(*log.lock().unwrap(), ["a-hook", "m-hook", "z-hook"]);
}
