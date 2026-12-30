//! Commit retry prepare-cursor resume oracle for `WebRouteAdmission` (P-ING-04, issue #10192).
//!
//! ## ABI.md Boundary Note
//! Web route retry integration tests in `id-web` exercise Rust HTTP route handling only and do not define or invoke Roc host ABI shims.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `6dab0209f153d4d6e52760216f618251ede3eb76` (Refs #20792, Refs #20785).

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
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

struct ToggleReauth {
    allow: Mutex<bool>,
}

impl Reauthorizer for ToggleReauth {
    fn policy_epoch(&self) -> u64 {
        2
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        if *self.allow.lock().unwrap() {
            Ok(())
        } else {
            Err(AdmissionRejection::Policy {
                problem: "temporarily denied".to_owned(),
            })
        }
    }
}

struct CountingPrepare {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl PrepareHook for CountingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/count"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Annotate(vec![
            Annotation::new("ns/count", "once", b"yes".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn retrying_after_reauth_denial_starts_fresh_and_reruns_prepare_hook() {
    let reauth = Arc::new(ToggleReauth {
        allow: Mutex::new(false),
    });
    let calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        reauth.clone(),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(CountingPrepare {
        id: HookId::new("prep-once").unwrap(),
        calls: calls.clone(),
    }));
    let admission = WebRouteAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier("alice", &alice, route_payload("POST", "/items/1"));
    let err = admission
        .admit_route(op("op-skip-prep"), &env, &ctx("alice"), |req| {
            Ok(req.path.clone())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    *reauth.allow.lock().unwrap() = true;
    let outcome = admission
        .admit_route(op("op-skip-prep"), &env, &ctx("alice"), |req| {
            Ok(req.path.clone())
        })
        .unwrap();
    let WebRouteAdmissionOutcome::Committed { annotations, .. } = outcome else {
        panic!("expected Committed outcome");
    };
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(annotations.len(), 1);
}
