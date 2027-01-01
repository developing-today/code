//! ## ABI.md Boundary Note
//! Web route replay-idempotency integration tests in `id-web` operate purely in Rust without exporting or consuming `roc_fx_*` / `roc_alloc` FFI symbols.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `5e8aba6169de11245558850f7de6124f9be0d3ac` (Refs #20792, Refs #20785).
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
fn five_replays_invoke_commit_exactly_once() {
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WebRouteAdmission::new(pipeline);
    let payload = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/api/idempotent".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let env = carrier(WEB_ROUTE_DOMAIN, "alice", &key(11), TENANT_A, payload);
    let commits = AtomicUsize::new(0);

    let first = admission
        .admit_route(op("op-idem"), &env, &ctx("alice", TENANT_A), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
    let first_id = match first {
        WebRouteAdmissionOutcome::Committed { receipt, .. } => *receipt.envelope_id(),
        WebRouteAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected commit"),
    };

    for _ in 0..5 {
        let replay = admission
            .admit_route(op("op-idem"), &env, &ctx("alice", TENANT_A), |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap();
        match replay {
            WebRouteAdmissionOutcome::AlreadyCommitted { receipt } => {
                assert_eq!(receipt.envelope_id(), &first_id);
            }
            WebRouteAdmissionOutcome::Committed { .. } => panic!("expected AlreadyCommitted"),
        }
    }
    assert_eq!(commits.load(Ordering::SeqCst), 1);
}
