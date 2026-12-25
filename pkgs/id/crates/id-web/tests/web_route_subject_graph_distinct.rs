#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, HookId, MemoryOperationLedger,
    MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent, OutboxHook, PrepareDecision,
    PrepareHook, PrepareInput, Reauthorizer,
};
use id_web::admission::{
    WEB_ROUTE_DOMAIN, WebRouteAdmission, WebRouteAdmissionOutcome, WebRouteRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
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

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WEB_ROUTE_DOMAIN.to_string()]),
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

fn route_payload(method: &str, path: &str) -> Vec<u8> {
    serde_json::to_vec(&WebRouteRequest {
        method: method.to_string(),
        path: path.to_string(),
        body_sha256: None,
    })
    .unwrap()
}

#[test]
fn web_route_optional_subject_and_graph_produce_distinct_envelope_ids() {
    let payload = route_payload("POST", "/v1/scoped");
    let pid = PayloadId::of(RAW, &payload).unwrap();
    let mk = |subj: Option<&str>, gr: Option<&str>| {
        let body = Body {
            domain: WEB_ROUTE_DOMAIN.to_string(),
            context: TENANT_A.to_string(),
            subject: subj.map(|s| ContentId::of_bytes(RAW, s.as_bytes()).unwrap()),
            graph: gr.map(|g| LogicalGraphId::new(RAW.digest(g.as_bytes()).unwrap())),
            predecessor: None,
            signer_id: "alice".to_string(),
            key: key(11).verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: pid.clone(),
            payload_length: payload.len() as u64,
        };
        Envelope::sign(body, payload.clone(), &key(11)).unwrap()
    };

    let e_none = mk(None, None);
    let e_subj = mk(Some("subj-1"), None);
    let e_both = mk(Some("subj-1"), Some("graph-1"));
    assert_ne!(e_none.id(RAW).unwrap(), e_subj.id(RAW).unwrap());
    assert_ne!(e_subj.id(RAW).unwrap(), e_both.id(RAW).unwrap());

    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);
    assert!(matches!(
        admission
            .admit_route(op("web-sg-1"), &e_both, &ctx("alice", TENANT_A), |_| Ok(()))
            .unwrap(),
        WebRouteAdmissionOutcome::Committed { .. }
    ));
}
