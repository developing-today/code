//! Three-hook prepare veto short-circuit oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn default_policy_gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(GatePolicy::default(), dir, ScopeBindingAuthorizer)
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

struct FirstAnn(HookId, Arc<AtomicUsize>);
impl PrepareHook for FirstAnn {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/first"
    }
    fn priority(&self) -> i32 {
        1
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.1.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Annotate(vec![
            Annotation::new("ns/first", "k", b"v".to_vec()).unwrap(),
        ])
    }
}

struct SecondVeto(HookId);
impl PrepareHook for SecondVeto {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/second"
    }
    fn priority(&self) -> i32 {
        2
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Veto {
            reason: "blocked by hook 2".to_string(),
        }
    }
}

struct ThirdNeverRuns(HookId, Arc<AtomicUsize>);
impl PrepareHook for ThirdNeverRuns {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/third"
    }
    fn priority(&self) -> i32 {
        3
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.1.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

#[test]
fn meta_veto_in_second_hook_short_circuits_third_hook_and_commit() {
    let first_runs = Arc::new(AtomicUsize::new(0));
    let third_runs = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(FirstAnn(
        HookId::new("h1").unwrap(),
        first_runs.clone(),
    )));
    pipeline.register_prepare(Arc::new(SecondVeto(HookId::new("h2").unwrap())));
    pipeline.register_prepare(Arc::new(ThirdNeverRuns(
        HookId::new("h3").unwrap(),
        third_runs.clone(),
    )));
    let admission = MetaProtocolAdmission::new(pipeline);

    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let commits = AtomicUsize::new(0);
    let err = admission
        .admit_request(OperationId::new("mp-vsc").unwrap(), &env, &ctx(), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "vetoed");
    assert_eq!(first_runs.load(Ordering::SeqCst), 1);
    assert_eq!(third_runs.load(Ordering::SeqCst), 0);
    assert_eq!(commits.load(Ordering::SeqCst), 0);
}
