//! Admission pipeline replay-after-outbox-retry integration tests.
//!
//! ABI drift audit boundary (Refs #20792, Refs #20785): pure-Rust integration
//! test suite with zero FFI exports, host shims, or Roc platform bindings;
//! audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` with no ABI drift.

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

struct FlakyOut(HookId, Arc<AtomicBool>, Arc<AtomicUsize>);
impl OutboxHook for FlakyOut {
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
fn replay_after_outbox_retry_skips_commit_and_outbox() {
    let fail = Arc::new(AtomicBool::new(true));
    let o_cnt = Arc::new(AtomicUsize::new(0));
    let c_cnt = Arc::new(AtomicUsize::new(0));
    let mut p = AdmissionPipeline::new(
        gate_alice(),
        FlexReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p.register_outbox(Arc::new(FlakyOut(
        HookId::new("o1").unwrap(),
        fail.clone(),
        o_cnt.clone(),
    )));
    let env = signed_env("alice", &key(11), TENANT_A, b"r-after-retry".to_vec());

    let c1 = c_cnt.clone();
    let _ = p
        .run(op("st-rar-1"), &env, &ctx("alice", TENANT_A), |_| {
            c1.fetch_add(1, Ordering::SeqCst);
            Ok::<_, String>(())
        })
        .unwrap();
    fail.store(false, Ordering::SeqCst);
    let _ = p.retry_outbox().unwrap();
    assert_eq!(o_cnt.load(Ordering::SeqCst), 1);

    let c2 = c_cnt.clone();
    let replay = p
        .run(op("st-rar-1"), &env, &ctx("alice", TENANT_A), |_| {
            c2.fetch_add(1, Ordering::SeqCst);
            Ok::<_, String>(())
        })
        .unwrap();
    assert!(matches!(replay, PipelineOutcome::AlreadyCommitted { .. }));
    assert_eq!(c_cnt.load(Ordering::SeqCst), 1);
    assert_eq!(o_cnt.load(Ordering::SeqCst), 1);
}
