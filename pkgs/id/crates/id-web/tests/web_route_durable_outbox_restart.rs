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

struct RestartOutbox {
    id: HookId,
    fail: bool,
    n: Arc<AtomicUsize>,
}

impl OutboxHook for RestartOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail {
            Err("down".to_string())
        } else {
            self.n.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn durable_outbox_drains_after_web_route_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_path = dir.path().join("ledger");
    let outbox_path = dir.path().join("outbox");
    let n = Arc::new(AtomicUsize::new(0));

    {
        let mut p1 = AdmissionPipeline::new(
            gate_alice(),
            AllowReauth::new(1),
            Arc::new(FileOperationLedger::new(&ledger_path)),
            Arc::new(FileOutboxJournal::new(&outbox_path)),
        );
        p1.register_outbox(Arc::new(RestartOutbox {
            id: HookId::new("sink").unwrap(),
            fail: true,
            n: n.clone(),
        }));
        let admission = WebRouteAdmission::new(p1);
        let payload = serde_json::to_vec(&WebRouteRequest {
            method: "POST".to_string(),
            path: "/api/restart-ob".to_string(),
            body_sha256: None,
        })
        .unwrap();
        let env = carrier(WEB_ROUTE_DOMAIN, "alice", &key(11), TENANT_A, payload);
        admission
            .admit_route(op("op-rob"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
            .unwrap();
    }
    assert_eq!(n.load(Ordering::SeqCst), 0);

    let mut p2 = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(FileOperationLedger::new(&ledger_path)),
        Arc::new(FileOutboxJournal::new(&outbox_path)),
    );
    p2.register_outbox(Arc::new(RestartOutbox {
        id: HookId::new("sink").unwrap(),
        fail: false,
        n: n.clone(),
    }));
    let restarted = WebRouteAdmission::new(p2);
    assert!(restarted.pipeline().retry_outbox().unwrap().is_empty());
    assert_eq!(n.load(Ordering::SeqCst), 1);
}
