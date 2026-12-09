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
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook,
    PrepareInput, Reauthorizer,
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

struct FlakyOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for FlakyOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("temporary webhook outage".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn failed_outbox_reports_pending_and_recovers_on_retry() {
    let alice = key(11);
    let fail = Arc::new(AtomicBool::new(true));
    let delivered = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_with_alice_bob(),
        FlexReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(FlakyOutbox {
        id: HookId::new("webhook").unwrap(),
        fail: fail.clone(),
        delivered: delivered.clone(),
    }));
    let admission = WebRouteAdmission::new(pipeline);

    let payload = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/api/notify".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let env = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, payload);
    let out = admission
        .admit_route(op("op-outbox"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap();
    match out {
        WebRouteAdmissionOutcome::Committed { pending_outbox, .. } => {
            assert_eq!(pending_outbox, vec![HookId::new("webhook").unwrap()]);
        }
        WebRouteAdmissionOutcome::AlreadyCommitted { .. } => panic!("unexpected replay"),
    }
    assert_eq!(delivered.load(Ordering::SeqCst), 0);

    fail.store(false, Ordering::SeqCst);
    let still_pending = admission.pipeline().retry_outbox().unwrap();
    assert!(still_pending.is_empty());
    assert_eq!(delivered.load(Ordering::SeqCst), 1);
}
