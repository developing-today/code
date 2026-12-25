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

#[test]
fn unknown_and_mismatched_signer_keys_are_refused() {
    let mallory = key(33);
    let payload = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/api/signer".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);

    let unknown = carrier(
        WEB_ROUTE_DOMAIN,
        "mallory",
        &mallory,
        TENANT_A,
        payload.clone(),
    );
    let err1 = admission
        .admit_route(
            op("op-unk"),
            &unknown,
            &ctx("mallory", TENANT_A),
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err1.stage(), "gate");
    assert_eq!(err1.class(), "signer_binding");

    let wrong_key = carrier(WEB_ROUTE_DOMAIN, "alice", &mallory, TENANT_A, payload);
    let err2 = admission
        .admit_route(op("op-wk"), &wrong_key, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(err2.stage(), "gate");
    assert_eq!(err2.class(), "signer_binding");
    assert!(ledger.entry(&op("op-unk")).is_none());
    assert!(ledger.entry(&op("op-wk")).is_none());
}
