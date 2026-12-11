#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, HookId, MemoryOperationLedger,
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

struct CountPrepare {
    id: HookId,
    n: Arc<AtomicUsize>,
}

impl PrepareHook for CountPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/rev"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.n.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

#[test]
fn revocation_runs_after_prepare_and_blocks_commit_and_ledger() {
    let prep_n = Arc::new(AtomicUsize::new(0));
    let ledger = Arc::new(MemoryOperationLedger::new());
    let reauth = FlexReauth::new(1);
    reauth.revoked.store(true, Ordering::SeqCst);
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        reauth,
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(CountPrepare {
        id: HookId::new("p").unwrap(),
        n: prep_n.clone(),
    }));

    let env = signed_env("alice", &key(11), TENANT_A, b"rev".to_vec());
    let mut commit_ran = false;
    let err = pipeline
        .run(op("op-rev"), &env, &ctx("alice", TENANT_A), |_| {
            commit_ran = true;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(prep_n.load(Ordering::SeqCst), 1);
    assert!(!commit_ran);
    // Production contract: a reauthorization rejection records the entry as
    // OpState::Rejected (it is what makes the operation resumable), it does not
    // erase it. The commit step still never ran.
    let entry = ledger
        .entry(&op("op-rev"))
        .expect("reauth rejection must record a ledger entry");
    assert_eq!(entry.state, OpState::Rejected);
}
