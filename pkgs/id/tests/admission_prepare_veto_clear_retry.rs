#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOutboxJournal, HookId, MemoryOperationLedger,
    MemoryOutboxJournal, OpState, OperationId, OperationLedger, OutboxEvent, OutboxHook,
    PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
}

impl FlexReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self {
            epoch: AtomicU64::new(epoch),
            revoked: AtomicBool::new(false),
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
        if self.revoked.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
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
        "ns/guard"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        if self.veto.load(Ordering::SeqCst) {
            PrepareDecision::Veto {
                reason: "maintenance".to_string(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

#[test]
fn prepare_veto_blocks_then_succeeds_once_cleared() {
    let veto = Arc::new(AtomicBool::new(true));
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        FlexReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(ToggleVeto {
        id: HookId::new("maint").unwrap(),
        veto: veto.clone(),
    }));

    let env = signed_env("alice", &key(11), TENANT_A, b"retry-me".to_vec());
    let err = pipeline
        .run(op("op-maint"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    let vetoed = ledger
        .entry(&op("op-maint"))
        .expect("vetoed op records a ledger entry");
    assert_eq!(vetoed.state, OpState::Rejected);

    veto.store(false, Ordering::SeqCst);
    let ok = pipeline
        .run(op("op-maint"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap();
    assert!(matches!(ok, PipelineOutcome::Committed { .. }));
    assert!(ledger.entry(&op("op-maint")).is_some());
}
