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
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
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

fn gate_with_alice_bob() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WEB_ROUTE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct FlexReauth {
    epoch: AtomicU64,
    revoked: AtomicBool,
    calls: AtomicUsize,
}

impl FlexReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self {
            epoch: AtomicU64::new(epoch),
            revoked: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
        })
    }
}

impl Reauthorizer for FlexReauth {
    fn policy_epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.revoked.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

#[test]
fn multi_tenant_and_multi_signer_isolation_holds() {
    let alice = key(11);
    let bob = key(22);
    let pipeline = AdmissionPipeline::new(
        gate_with_alice_bob(),
        FlexReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);

    let pa = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/a".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let pb = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/b".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let env_a = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, pa);
    let env_b = carrier(WEB_ROUTE_DOMAIN, "bob", &bob, TENANT_B, pb);

    let cross_tenant = admission
        .admit_route(
            op("op-cross-t"),
            &env_a,
            &ctx("alice", TENANT_B),
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(cross_tenant.stage(), "gate");
    assert_eq!(cross_tenant.class(), "unauthorized");

    let cross_principal = admission
        .admit_route(op("op-cross-p"), &env_a, &ctx("bob", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(cross_principal.stage(), "gate");
    assert_eq!(cross_principal.class(), "signer_binding");

    let ok_a = admission
        .admit_route(op("op-a"), &env_a, &ctx("alice", TENANT_A), |_| Ok("a"))
        .unwrap();
    let ok_b = admission
        .admit_route(op("op-b"), &env_b, &ctx("bob", TENANT_B), |_| Ok("b"))
        .unwrap();
    assert!(matches!(
        ok_a,
        WebRouteAdmissionOutcome::Committed { result: "a", .. }
    ));
    assert!(matches!(
        ok_b,
        WebRouteAdmissionOutcome::Committed { result: "b", .. }
    ));
}
