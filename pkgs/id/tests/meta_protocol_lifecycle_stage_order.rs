//! Lifecycle stage ordering oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).
//!
//! ABI boundary note: host-side Rust integration test exercising `MetaProtocolAdmission`,
//! `AdmissionPipeline`, and `AdmissionGate` strictly above the Plaza guest ABI v1 boundary
//! (`pkgs/id/examples/roc-world/ABI.md`, `platform.roc`); declares no FFI exports or Roc shims.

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

struct LogPrepare(HookId, Arc<Mutex<Vec<String>>>);
impl PrepareHook for LogPrepare {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/stage"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.1.lock().unwrap().push("prepare".to_string());
        PrepareDecision::Proceed
    }
}

struct LogReauth {
    log: Arc<Mutex<Vec<String>>>,
    expected_tenant: &'static str,
}
impl Reauthorizer for LogReauth {
    fn policy_epoch(&self) -> u64 {
        3
    }
    fn reauthorize(
        &self,
        r: &AdmissionReceipt,
        c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        assert_eq!(c.tenant_scope(), self.expected_tenant);
        assert_eq!(r.tenant_scope(), self.expected_tenant);
        self.log.lock().unwrap().push("reauth".to_string());
        Ok(())
    }
}

struct LogOutbox(HookId, Arc<Mutex<Vec<String>>>);
impl OutboxHook for LogOutbox {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.1.lock().unwrap().push("outbox".to_string());
        Ok(())
    }
}

#[test]
fn meta_lifecycle_runs_prepare_reauth_commit_outbox_in_order() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(LogReauth {
            log: log.clone(),
            expected_tenant: TENANT_A,
        }),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(LogPrepare(
        HookId::new("prep1").unwrap(),
        log.clone(),
    )));
    pipeline.register_outbox(Arc::new(LogOutbox(
        HookId::new("ob1").unwrap(),
        log.clone(),
    )));
    let admission = MetaProtocolAdmission::new(pipeline);

    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let log_commit = log.clone();
    let MetaProtocolAdmissionOutcome::Committed { policy_epoch, .. } = admission
        .admit_request(
            OperationId::new("mp-stage-1").unwrap(),
            &env,
            &ctx(),
            |_| {
                log_commit.lock().unwrap().push("commit".to_string());
                Ok(())
            },
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_eq!(policy_epoch, 3);
    assert_eq!(
        *log.lock().unwrap(),
        ["prepare", "reauth", "commit", "outbox"]
    );
}
