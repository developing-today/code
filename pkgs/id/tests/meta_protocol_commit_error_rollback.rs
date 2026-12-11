//! Commit-error rollback and clean retry oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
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

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        3
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct CountingOutbox {
    id: HookId,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.delivered.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn commit_closure_error_skips_outbox_and_leaves_operation_retryable() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let outbox_calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("ob-meta").unwrap(),
        delivered: outbox_calls.clone(),
    }));

    let admission = MetaProtocolAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let op_id = OperationId::new("meta-commit-err-1").unwrap();

    let err = admission
        .admit_request::<()>(op_id.clone(), &env, &ctx("alice"), |_| {
            Err("transient-store-write-error".to_string())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "commit");
    assert_eq!(err.class(), "commit_failed");
    assert_eq!(outbox_calls.load(Ordering::SeqCst), 0);
    // A commit failure keeps the ledger entry Admitted: the outcome is
    // unknown and the operation stays resumable (production contract in
    // id-store's admission pipeline and its commit-failure unit test).
    let entry = ledger
        .entry(&op_id)
        .expect("failed-commit operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);

    // Retrying the same OperationId after the transient commit failure succeeds cleanly.
    let outcome = admission
        .admit_request(op_id.clone(), &env, &ctx("alice"), |req| {
            Ok(matches!(req, MetaRequest::List))
        })
        .unwrap();
    assert!(matches!(
        outcome,
        MetaProtocolAdmissionOutcome::Committed { result: true, .. }
    ));
    assert_eq!(outbox_calls.load(Ordering::SeqCst), 1);
    assert!(ledger.entry(&op_id).is_some());
}
