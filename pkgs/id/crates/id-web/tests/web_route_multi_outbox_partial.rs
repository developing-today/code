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

struct SelOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    n: Arc<AtomicUsize>,
}

impl OutboxHook for SelOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("fail".to_string())
        } else {
            self.n.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn partial_outbox_failure_retries_only_the_failed_hook() {
    let n1 = Arc::new(AtomicUsize::new(0));
    let n2 = Arc::new(AtomicUsize::new(0));
    let n3 = Arc::new(AtomicUsize::new(0));
    let fail2 = Arc::new(AtomicBool::new(true));

    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(SelOutbox {
        id: HookId::new("o1").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        n: n1.clone(),
    }));
    pipeline.register_outbox(Arc::new(SelOutbox {
        id: HookId::new("o2").unwrap(),
        fail: fail2.clone(),
        n: n2.clone(),
    }));
    pipeline.register_outbox(Arc::new(SelOutbox {
        id: HookId::new("o3").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        n: n3.clone(),
    }));
    let admission = WebRouteAdmission::new(pipeline);

    let payload = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/api/multi-ob".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let env = carrier(WEB_ROUTE_DOMAIN, "alice", &key(11), TENANT_A, payload);
    let out = admission
        .admit_route(op("op-mob"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap();
    match out {
        WebRouteAdmissionOutcome::Committed { pending_outbox, .. } => {
            assert_eq!(pending_outbox, vec![HookId::new("o2").unwrap()]);
        }
        WebRouteAdmissionOutcome::AlreadyCommitted { .. } => panic!("unexpected replay"),
    }
    assert_eq!(
        (
            n1.load(Ordering::SeqCst),
            n2.load(Ordering::SeqCst),
            n3.load(Ordering::SeqCst)
        ),
        (1, 0, 1)
    );

    fail2.store(false, Ordering::SeqCst);
    assert!(admission.pipeline().retry_outbox().unwrap().is_empty());
    assert_eq!(
        (
            n1.load(Ordering::SeqCst),
            n2.load(Ordering::SeqCst),
            n3.load(Ordering::SeqCst)
        ),
        (1, 1, 1)
    );
}
