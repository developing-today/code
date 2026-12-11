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

fn route_payload(method: &str, path: &str) -> Vec<u8> {
    serde_json::to_vec(&WebRouteRequest {
        method: method.to_string(),
        path: path.to_string(),
        body_sha256: None,
    })
    .unwrap()
}

struct CondOut(HookId, Arc<AtomicBool>, Arc<AtomicUsize>);
impl OutboxHook for CondOut {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.1.load(Ordering::SeqCst) {
            Err("down".to_string())
        } else {
            self.2.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn web_route_file_outbox_selective_recovery_across_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let ldir = tmp.path().join("ledger");
    let odir = tmp.path().join("outbox");
    let ok_f = Arc::new(AtomicBool::new(false));
    let fail_f = Arc::new(AtomicBool::new(true));
    let c1 = Arc::new(AtomicUsize::new(0));
    let c2 = Arc::new(AtomicUsize::new(0));
    let env = carrier(
        WEB_ROUTE_DOMAIN,
        "alice",
        &key(11),
        TENANT_A,
        route_payload("POST", "/fosr"),
    );

    {
        let mut p = AdmissionPipeline::new(
            gate_alice(),
            AllowReauth::new(1),
            Arc::new(FileOperationLedger::new(&ldir)),
            Arc::new(FileOutboxJournal::new(&odir)),
        );
        p.register_outbox(Arc::new(CondOut(
            HookId::new("o1").unwrap(),
            ok_f.clone(),
            c1.clone(),
        )));
        p.register_outbox(Arc::new(CondOut(
            HookId::new("o2").unwrap(),
            fail_f.clone(),
            c2.clone(),
        )));
        let adm = WebRouteAdmission::new(p);
        let _ = adm
            .admit_route(op("web-fosr-1"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
            .unwrap();
        assert_eq!(
            (c1.load(Ordering::SeqCst), c2.load(Ordering::SeqCst)),
            (1, 0)
        );
    }

    fail_f.store(false, Ordering::SeqCst);
    let mut p2 = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(FileOperationLedger::new(&ldir)),
        Arc::new(FileOutboxJournal::new(&odir)),
    );
    p2.register_outbox(Arc::new(CondOut(
        HookId::new("o1").unwrap(),
        ok_f,
        c1.clone(),
    )));
    p2.register_outbox(Arc::new(CondOut(
        HookId::new("o2").unwrap(),
        fail_f,
        c2.clone(),
    )));
    let remaining = p2.retry_outbox().unwrap();
    assert!(
        remaining.is_empty(),
        "all pending outbox deliveries drained on retry"
    );
    assert_eq!(
        (c1.load(Ordering::SeqCst), c2.load(Ordering::SeqCst)),
        (1, 1)
    );
}
