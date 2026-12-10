//! Replay and idempotency matrix over `FileOperationLedger` and
//! `MemoryOperationLedger` (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, OperationId, PipelineOutcome,
    Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/ledger-matrix/test";

struct AlwaysOk;
impl Reauthorizer for AlwaysOk {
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

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn carrier(signer: &str, k: &SigningKey, tenant: &str, payload: &[u8]) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), k).unwrap()
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

#[test]
fn rebinding_operation_id_across_payload_signer_or_tenant_is_rejected_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("admission-ledger");
    let outbox = dir.path().join("admission-outbox");
    let op = OperationId::new("op-matrix-1").unwrap();

    let alice = key(11);
    let bob = key(22);
    let env_orig = carrier("alice", &alice, "tenant-a", b"orig");
    let env_diff_payload = carrier("alice", &alice, "tenant-a", b"different");
    let env_diff_signer = carrier("bob", &bob, "tenant-a", b"orig");
    let env_diff_tenant = carrier("alice", &alice, "tenant-b", b"orig");

    {
        let p = AdmissionPipeline::new(
            gate(),
            Arc::new(AlwaysOk),
            Arc::new(FileOperationLedger::new(&ledger)),
            Arc::new(FileOutboxJournal::new(&outbox)),
        );
        let out = p
            .run(op.clone(), &env_orig, &ctx("alice", "tenant-a"), |_| Ok(()))
            .unwrap();
        assert!(matches!(out, PipelineOutcome::Committed { .. }));
    }

    // Reopen durable ledger and test exact replay + all three rebind axes.
    let p2 = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(FileOperationLedger::new(&ledger)),
        Arc::new(FileOutboxJournal::new(&outbox)),
    );
    assert!(matches!(
        p2.run(op.clone(), &env_orig, &ctx("alice", "tenant-a"), |_| Ok(()))
            .unwrap(),
        PipelineOutcome::AlreadyCommitted { .. }
    ));

    for (name, env, principal, tenant) in [
        ("different payload", &env_diff_payload, "alice", "tenant-a"),
        ("different signer", &env_diff_signer, "bob", "tenant-a"),
        ("different tenant", &env_diff_tenant, "alice", "tenant-b"),
    ] {
        let err = p2
            .run(op.clone(), env, &ctx(principal, tenant), |_| Ok(()))
            .unwrap_err();
        assert_eq!(err.class(), "replay", "{name}");
    }
}

#[test]
fn failed_commit_remains_resumable_with_same_operation_id() {
    let dir = tempfile::tempdir().unwrap();
    let p = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(FileOperationLedger::new(
            dir.path().join("admission-ledger"),
        )),
        Arc::new(FileOutboxJournal::new(dir.path().join("admission-outbox"))),
    );
    let op = OperationId::new("op-retry-commit").unwrap();
    let env = carrier("alice", &key(11), "tenant-a", b"work");

    let err = p
        .run(op.clone(), &env, &ctx("alice", "tenant-a"), |_| {
            Err("transient io error".to_string())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "commit");

    let commits = AtomicUsize::new(0);
    let ok = p
        .run(op, &env, &ctx("alice", "tenant-a"), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
    assert!(matches!(ok, PipelineOutcome::Committed { .. }));
    assert_eq!(commits.load(Ordering::SeqCst), 1);
}
