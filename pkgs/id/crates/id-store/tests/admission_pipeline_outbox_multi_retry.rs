//! Multi-attempt OutboxHook retry convergence oracle for `AdmissionPipeline::run` (issue #10192).
//!
//! ABI.md drift audit (2026-12-26T23:31:37Z, base `6b9baf186025`, Refs #20792, Refs #20785):
//! Audited line-by-line against `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-web-wasm/ABI.md`; pure safe Rust multi-attempt
//! `OutboxHook` retry convergence oracle for `AdmissionPipeline::run` with
//! zero FFI exports, `unsafe` blocks, or Roc host ABI drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/pipeline/oracle";
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: &[u8]) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
    fn policy_epoch(&self) -> u64 {
        1
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct FailTwiceOutbox {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl OutboxHook for FailTwiceOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            Err(format!("attempt {n} failed"))
        } else {
            Ok(())
        }
    }
}

#[test]
fn outbox_hook_converges_after_multiple_retry_attempts() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(FailTwiceOutbox {
        id: HookId::new("retry-hook").unwrap(),
        calls: calls.clone(),
    }));
    let alice = key(11);
    let c = ctx("alice");
    let env = carrier("alice", &alice, b"payload-1");
    let res = pipeline.run(op("op-mretry"), &env, &c, |_c| Ok(()));
    let PipelineOutcome::Committed { pending_outbox, .. } = res.unwrap() else {
        panic!("expected Committed outcome");
    };
    assert_eq!(pending_outbox, vec![HookId::new("retry-hook").unwrap()]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let still_pending = pipeline.retry_outbox().unwrap();
    assert_eq!(still_pending, vec![HookId::new("retry-hook").unwrap()]);
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let done = pipeline.retry_outbox().unwrap();
    assert!(done.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}
