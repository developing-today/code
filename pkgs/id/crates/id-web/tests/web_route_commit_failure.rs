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
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OpState,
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

struct CountingOutbox {
    id: HookId,
    count: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn commit_callback_error_leaves_resumable_entry_and_allows_retry() {
    let alice = key(11);
    let ledger = Arc::new(MemoryOperationLedger::new());
    let outbox_calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_with_alice_bob(),
        FlexReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("audit").unwrap(),
        count: outbox_calls.clone(),
    }));
    let admission = WebRouteAdmission::new(pipeline);

    let payload = serde_json::to_vec(&WebRouteRequest {
        method: "PUT".to_string(),
        path: "/api/state".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let env = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, payload);
    let op_id = op("op-commit-fail");

    let err = admission
        .admit_route::<()>(op_id.clone(), &env, &ctx("alice", TENANT_A), |_| {
            Err("transient backend error".to_string())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "commit");
    // Production contract: a commit failure leaves the ledger entry in
    // OpState::Admitted — the outcome is unknown and the operation is
    // resumable — rather than removing the entry.
    let entry = ledger.entry(&op_id).expect("resumable ledger entry");
    assert_eq!(entry.state, OpState::Admitted);
    assert_eq!(outbox_calls.load(Ordering::SeqCst), 0);

    let ok = admission
        .admit_route(op_id.clone(), &env, &ctx("alice", TENANT_A), |_| {
            Ok("saved")
        })
        .unwrap();
    match ok {
        WebRouteAdmissionOutcome::Committed { result, .. } => assert_eq!(result, "saved"),
        WebRouteAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected fresh commit"),
    }
    assert!(ledger.entry(&op_id).is_some());
    assert_eq!(outbox_calls.load(Ordering::SeqCst), 1);
}
