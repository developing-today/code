//! Descending outbox hook priority oracle for `AdmissionPipeline::run_transport_verified` (#10192).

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

struct PrioOutbox {
    id: HookId,
    prio: i32,
    trace: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for PrioOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.trace.lock().unwrap().push(self.id.as_str().to_owned());
        Ok(())
    }
}

#[test]
fn tv_outbox_hooks_deliver_in_descending_priority_order() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = memory_pipeline(Arc::new(AllowReauth));
    pipeline.register_outbox(Arc::new(PrioOutbox {
        id: HookId::new("low").unwrap(),
        prio: -2,
        trace: Arc::clone(&trace),
    }));
    pipeline.register_outbox(Arc::new(PrioOutbox {
        id: HookId::new("top").unwrap(),
        prio: 50,
        trace: Arc::clone(&trace),
    }));
    pipeline.register_outbox(Arc::new(PrioOutbox {
        id: HookId::new("mid").unwrap(),
        prio: 10,
        trace: Arc::clone(&trace),
    }));

    let env = carrier(
        DOMAIN,
        "peer-alpha",
        &key(11),
        TENANT_A,
        b"tv-out-prio".to_vec(),
    );
    let outcome = pipeline
        .run_transport_verified(
            OperationId::new("op-tv-prio-out").unwrap(),
            &env,
            &ctx("peer-alpha", TENANT_A),
            bridge_claims(),
            |_r, _c, _cl| Ok(()),
            |_input: &CommitInput<'_>| Ok(()),
        )
        .unwrap();

    assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
    assert_eq!(*trace.lock().unwrap(), vec!["top", "mid", "low"]);
}
