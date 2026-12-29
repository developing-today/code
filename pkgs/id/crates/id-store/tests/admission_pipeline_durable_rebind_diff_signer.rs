//! Durable cross-signer OperationId rebind refusal oracle for `AdmissionPipeline::run` (issue #10192).
//!
//! ABI.md drift audit (2026-12-26T21:08:27Z, base `d63271e7317c`, Refs #20792, Refs #20785):
//! Audited line-by-line against `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-web-wasm/ABI.md`; pure safe Rust durable cross-signer
//! `OperationId` rebind refusal oracle for `AdmissionPipeline::run` with zero
//! FFI exports, `unsafe` blocks, or Roc host ABI drift.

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
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OutboxEvent, OutboxHook,
    PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

fn gate_two_signers() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

#[test]
fn durable_operation_id_rebind_by_different_signer_is_refused_after_restart() {
    let durable_dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let bob = key(22);
    let ca = ctx("alice");
    let cb = ctx("bob");
    let env_a = carrier("alice", &alice, b"payload-1");
    let env_b = carrier("bob", &bob, b"payload-2");
    {
        let pipeline = AdmissionPipeline::new(
            gate_two_signers(),
            Arc::new(AlwaysAllow),
            Arc::new(FileOperationLedger::new(durable_dir.path().join("ledger"))),
            Arc::new(FileOutboxJournal::new(durable_dir.path().join("outbox"))),
        );
        let res = pipeline.run(op("op-rebind"), &env_a, &ca, |_c| Ok(()));
        assert!(matches!(res.unwrap(), PipelineOutcome::Committed { .. }));
    }

    let pipeline = AdmissionPipeline::new(
        gate_two_signers(),
        Arc::new(AlwaysAllow),
        Arc::new(FileOperationLedger::new(durable_dir.path().join("ledger"))),
        Arc::new(FileOutboxJournal::new(durable_dir.path().join("outbox"))),
    );
    let res = pipeline.run(op("op-rebind"), &env_b, &cb, |_c| Ok(()));
    let err = res.unwrap_err();
    assert_eq!(err.stage(), "replay");
}
