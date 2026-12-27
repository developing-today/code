#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, HookId, MemoryOperationLedger,
    MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent, OutboxHook, PipelineOutcome,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_env(signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_string(),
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
        GatePolicy::admitting([DOMAIN.to_string()]),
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

use id::admission::FileOutboxJournal;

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
fn file_outbox_partial_delivery_persists_across_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let ldir = tmp.path().join("ledger");
    let odir = tmp.path().join("outbox");
    let ok_f = Arc::new(AtomicBool::new(false));
    let fail_f = Arc::new(AtomicBool::new(true));
    let c1 = Arc::new(AtomicUsize::new(0));
    let c2 = Arc::new(AtomicUsize::new(0));
    let env = signed_env("alice", &key(11), TENANT_A, b"part-restart".to_vec());

    {
        let mut p = AdmissionPipeline::new(
            gate_alice(),
            FlexReauth::new(1),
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
        let _ = p
            .run(op("st-fop-1"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
            .unwrap();
        assert_eq!(
            (c1.load(Ordering::SeqCst), c2.load(Ordering::SeqCst)),
            (1, 0)
        );
    }

    fail_f.store(false, Ordering::SeqCst);
    let mut p2 = AdmissionPipeline::new(
        gate_alice(),
        FlexReauth::new(1),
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
    assert!(remaining.is_empty());
    assert_eq!(
        (c1.load(Ordering::SeqCst), c2.load(Ordering::SeqCst)),
        (1, 1)
    );
}
