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
fn invalid_http_methods_are_refused_before_commit() {
    let alice = key(11);
    let bad_methods = [
        "",
        "get",
        "Post",
        "POST ",
        " GET",
        "GET/1",
        "DELETE-ALL",
        "123",
    ];
    for (idx, method) in bad_methods.iter().enumerate() {
        let ledger = Arc::new(MemoryOperationLedger::new());
        let pipeline = AdmissionPipeline::new(
            gate_with_alice_bob(),
            FlexReauth::new(1),
            ledger.clone(),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let admission = WebRouteAdmission::new(pipeline);
        let payload = serde_json::to_vec(&WebRouteRequest {
            method: (*method).to_string(),
            path: "/api/items".to_string(),
            body_sha256: None,
        })
        .unwrap();
        let env = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, payload);
        let op_id = op(&format!("op-bad-method-{idx}"));
        let mut committed = false;
        let err = admission
            .admit_route(op_id.clone(), &env, &ctx("alice", TENANT_A), |_| {
                committed = true;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "method={method:?}");
        assert_eq!(err.class(), "malformed", "method={method:?}");
        assert!(!committed, "method={method:?} must never invoke commit");
        assert!(ledger.entry(&op_id).is_none());
    }
}

#[test]
fn valid_uppercase_ascii_methods_commit_cleanly() {
    let alice = key(11);
    let good_methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = AdmissionPipeline::new(
        gate_with_alice_bob(),
        FlexReauth::new(2),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);
    for (idx, method) in good_methods.iter().enumerate() {
        let payload = serde_json::to_vec(&WebRouteRequest {
            method: (*method).to_string(),
            path: format!("/v1/resource/{idx}"),
            body_sha256: None,
        })
        .unwrap();
        let env = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, payload);
        let out = admission
            .admit_route(
                op(&format!("op-good-method-{idx}")),
                &env,
                &ctx("alice", TENANT_A),
                |req| Ok(req.method.clone()),
            )
            .unwrap();
        match out {
            WebRouteAdmissionOutcome::Committed {
                result, request, ..
            } => {
                assert_eq!(result, *method);
                assert_eq!(request.method, *method);
            }
            WebRouteAdmissionOutcome::AlreadyCommitted { .. } => panic!("unexpected replay"),
        }
    }
}
