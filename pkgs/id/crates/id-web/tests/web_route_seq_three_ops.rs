//! Sequential multi-operation ledger independence oracle for `WebRouteAdmission` (P-ING-04, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};
use id_web::admission::{
    WEB_ROUTE_DOMAIN, WebRouteAdmission, WebRouteAdmissionOutcome, WebRouteRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn route_payload(method: &str, path: &str) -> Vec<u8> {
    serde_json::to_vec(&WebRouteRequest {
        method: method.to_owned(),
        path: path.to_owned(),
        body_sha256: None,
    })
    .unwrap()
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: WEB_ROUTE_DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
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

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WEB_ROUTE_DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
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

#[test]
fn three_sequential_operations_commit_independently() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);
    let alice = key(11);
    let e1 = carrier("alice", &alice, route_payload("POST", "/a"));
    let e2 = carrier("alice", &alice, route_payload("PUT", "/b"));
    let e3 = carrier("alice", &alice, route_payload("DELETE", "/c"));
    assert!(matches!(
        admission
            .admit_route(op("op-1"), &e1, &ctx("alice"), |r| Ok(r.path.clone()))
            .unwrap(),
        WebRouteAdmissionOutcome::Committed { .. }
    ));
    assert!(matches!(
        admission
            .admit_route(op("op-2"), &e2, &ctx("alice"), |r| Ok(r.path.clone()))
            .unwrap(),
        WebRouteAdmissionOutcome::Committed { .. }
    ));
    assert!(matches!(
        admission
            .admit_route(op("op-3"), &e3, &ctx("alice"), |r| Ok(r.path.clone()))
            .unwrap(),
        WebRouteAdmissionOutcome::Committed { .. }
    ));
    assert!(ledger.entry(&op("op-1")).is_some());
    assert!(ledger.entry(&op("op-2")).is_some());
    assert!(ledger.entry(&op("op-3")).is_some());
}
