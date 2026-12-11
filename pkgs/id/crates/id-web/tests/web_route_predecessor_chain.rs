#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_web::admission::{
    WEB_ROUTE_DOMAIN, WebRouteAdmission, WebRouteAdmissionOutcome, WebRouteRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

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

fn route_payload(method: &str, path: &str) -> Vec<u8> {
    let req = WebRouteRequest {
        method: method.to_string(),
        path: path.to_string(),
        body_sha256: None,
    };
    serde_json::to_vec(&req).unwrap()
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

#[test]
fn web_route_admits_predecessor_linked_envelopes_with_distinct_ids() {
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);

    let p1 = route_payload("POST", "/v1/step/1");
    let e1 = carrier(WEB_ROUTE_DOMAIN, "alice", &key(11), TENANT_A, p1);
    let id1 = e1.id(RAW).unwrap();

    let p2 = route_payload("POST", "/v1/step/2");
    let b2 = Body {
        domain: WEB_ROUTE_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: Some(id1.clone()),
        signer_id: "alice".to_string(),
        key: key(11).verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &p2).unwrap(),
        payload_length: p2.len() as u64,
    };
    let e2 = Envelope::sign(b2, p2, &key(11)).unwrap();
    let id2 = e2.id(RAW).unwrap();
    assert_ne!(id1, id2);

    let o1 = admission
        .admit_route(op("chain-1"), &e1, &ctx("alice", TENANT_A), |r| {
            Ok(r.path.clone())
        })
        .unwrap();
    let o2 = admission
        .admit_route(op("chain-2"), &e2, &ctx("alice", TENANT_A), |r| {
            Ok(r.path.clone())
        })
        .unwrap();
    let r2 = admission
        .admit_route(op("chain-2"), &e2, &ctx("alice", TENANT_A), |_| {
            Ok("dup".to_string())
        })
        .unwrap();

    assert!(matches!(o1, WebRouteAdmissionOutcome::Committed { .. }));
    assert!(matches!(o2, WebRouteAdmissionOutcome::Committed { .. }));
    assert!(matches!(
        r2,
        WebRouteAdmissionOutcome::AlreadyCommitted { .. }
    ));
}
