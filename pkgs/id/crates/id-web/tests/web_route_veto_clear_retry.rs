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
    MemoryOutboxJournal, OpState, OperationId, OperationLedger, OutboxEvent, OutboxHook,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

struct ToggleVeto {
    id: HookId,
    veto: Arc<AtomicBool>,
}

impl PrepareHook for ToggleVeto {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/web-veto"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        if self.veto.load(Ordering::SeqCst) {
            PrepareDecision::Veto {
                reason: "paused".to_string(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

#[test]
fn web_route_prepare_veto_blocks_then_commits_when_cleared() {
    let veto = Arc::new(AtomicBool::new(true));
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(ToggleVeto {
        id: HookId::new("pause").unwrap(),
        veto: veto.clone(),
    }));
    let admission = WebRouteAdmission::new(pipeline);

    let payload = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/api/retry".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let env = carrier(WEB_ROUTE_DOMAIN, "alice", &key(11), TENANT_A, payload);

    let err = admission
        .admit_route(op("op-vc"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    let entry = ledger
        .entry(&op("op-vc"))
        .expect("vetoed op records a ledger entry");
    assert!(matches!(entry.state, OpState::Rejected));

    veto.store(false, Ordering::SeqCst);
    let ok = admission
        .admit_route(op("op-vc"), &env, &ctx("alice", TENANT_A), |_| Ok("ok"))
        .unwrap();
    assert!(matches!(
        ok,
        WebRouteAdmissionOutcome::Committed { result: "ok", .. }
    ));
}
