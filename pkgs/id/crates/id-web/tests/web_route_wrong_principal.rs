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
fn web_route_refuses_wrong_principal_without_running_handler() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);
    let env = carrier(
        WEB_ROUTE_DOMAIN,
        "alice",
        &key(11),
        TENANT_A,
        route_payload("POST", "/v1/items"),
    );
    let runs = Arc::new(AtomicUsize::new(0));
    let runs_c = runs.clone();

    let err = admission
        .admit_route(
            op("web-wrong-principal-1"),
            &env,
            &ctx("mallory", TENANT_A),
            move |_| {
                runs_c.fetch_add(1, Ordering::SeqCst);
                Ok(1u32)
            },
        )
        .unwrap_err();

    assert!(format!("{err:?}").contains("Unauthorized") || format!("{err:?}").contains("Gate"));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    assert!(ledger.entry(&op("web-wrong-principal-1")).is_none());
}
