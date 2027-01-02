//! ABI.md drift audit (Run 263, 2027-01-02T04:31:11Z, model: Gemini [generic]):
//! Pure Rust host-side integration oracle for `MetaProtocolAdmission` / `AdmissionPipeline`.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Chained PrepareInput annotations visibility oracle for MetaProtocolAdmission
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
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

fn gate_for_key(k: &SigningKey) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn gate() -> AdmissionGate {
    gate_for_key(&key(11))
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

struct EmitFirst(HookId);
impl PrepareHook for EmitFirst {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/first"
    }
    fn priority(&self) -> i32 {
        1
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        assert!(input.annotations.is_empty());
        PrepareDecision::Annotate(vec![
            Annotation::new("ns/first", "tag", b"v1".to_vec()).unwrap(),
        ])
    }
}

struct ObserveSecond {
    id: HookId,
    seen: Arc<Mutex<Vec<(String, String, Vec<u8>)>>>,
}
impl PrepareHook for ObserveSecond {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/second"
    }
    fn priority(&self) -> i32 {
        2
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        let mut guard = self.seen.lock().unwrap();
        for ann in input.annotations {
            guard.push((
                ann.namespace().to_string(),
                ann.key().to_string(),
                ann.value().to_vec(),
            ));
        }
        PrepareDecision::Annotate(vec![
            Annotation::new("ns/second", "ack", b"ok".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn meta_second_prepare_hook_sees_first_hook_annotations() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(ObserveSecond {
        id: HookId::new("h2").unwrap(),
        seen: seen.clone(),
    }));
    pipeline.register_prepare(Arc::new(EmitFirst(HookId::new("h1").unwrap())));
    let admission = MetaProtocolAdmission::new(pipeline);

    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let MetaProtocolAdmissionOutcome::Committed { annotations, .. } = admission
        .admit_request(
            OperationId::new("mp-prior-ann").unwrap(),
            &env,
            &ctx(),
            |_| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_eq!(
        *seen.lock().unwrap(),
        vec![("ns/first".to_string(), "tag".to_string(), b"v1".to_vec())]
    );
    let keys: Vec<&str> = annotations.iter().map(Annotation::key).collect();
    assert_eq!(keys, ["tag", "ack"]);
}
