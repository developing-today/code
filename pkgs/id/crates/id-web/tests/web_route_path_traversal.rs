//! ABI.md drift-audit note (Run 135, 2026-12-27T20:22:22Z, Refs #20792, Refs #20785).
//! Re-audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
//! and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
//! Scope: pure safe Rust WebRouteAdmission path-traversal integration test;
//! zero unsafe blocks, zero FFI exports, and zero Roc host ABI shims.
//! Drift status: none observed at base commit de2fe9d0e2baec41c3eb0ad25f7ccebbfe318c02.
// ABI scope: pure Rust id-web admission/route path-traversal integration test.
// Outside the Wasm32 guest FFI boundaries in `pkgs/id/examples/roc-world/ABI.md`
// (Plaza ABI v1) and `pkgs/id/examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1);
// defines no FFI exports, host shims, or Roc platform bindings.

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
fn relative_and_parent_traversal_paths_are_refused_before_commit() {
    let alice = key(11);
    let bad_paths = [
        "",
        "api/items",
        "../etc/passwd",
        "/api/../secret",
        "/a/b/..",
        "/..",
    ];
    for (idx, path) in bad_paths.iter().enumerate() {
        let ledger = Arc::new(MemoryOperationLedger::new());
        let pipeline = AdmissionPipeline::new(
            gate_with_alice_bob(),
            FlexReauth::new(1),
            ledger.clone(),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let admission = WebRouteAdmission::new(pipeline);
        let payload = serde_json::to_vec(&WebRouteRequest {
            method: "GET".to_string(),
            path: (*path).to_string(),
            body_sha256: None,
        })
        .unwrap();
        let env = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, payload);
        let op_id = op(&format!("op-bad-path-{idx}"));
        let mut called = false;
        let err = admission
            .admit_route(op_id.clone(), &env, &ctx("alice", TENANT_A), |_| {
                called = true;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "path={path:?}");
        assert_eq!(err.class(), "malformed", "path={path:?}");
        assert!(!called);
        assert!(ledger.entry(&op_id).is_none());
    }
}

#[test]
fn valid_nested_absolute_paths_commit_with_exact_path_preserved() {
    let alice = key(11);
    let paths = [
        "/",
        "/health",
        "/api/v1/docs/123",
        "/search?q=alpha&limit=10",
    ];
    let pipeline = AdmissionPipeline::new(
        gate_with_alice_bob(),
        FlexReauth::new(4),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);
    for (idx, path) in paths.iter().enumerate() {
        let payload = serde_json::to_vec(&WebRouteRequest {
            method: "POST".to_string(),
            path: (*path).to_string(),
            body_sha256: None,
        })
        .unwrap();
        let env = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, payload);
        let out = admission
            .admit_route(
                op(&format!("op-ok-path-{idx}")),
                &env,
                &ctx("alice", TENANT_A),
                |req| Ok(req.path.clone()),
            )
            .unwrap();
        match out {
            WebRouteAdmissionOutcome::Committed { result, .. } => assert_eq!(result, *path),
            WebRouteAdmissionOutcome::AlreadyCommitted { .. } => panic!("unexpected replay"),
        }
    }
}
