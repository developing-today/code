//! Commit-error rollback and clean retry oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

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
use id_core::signed_envelope::{Body, Envelope as SignedEnvelope, PayloadId, SUITE_ED25519};
use id_sync::envelope::{
    Envelope as FriendEnvelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN, FriendEnvelopeAdmission,
    FriendEnvelopeAdmissionOutcome,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    k.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn signed_friend(from_key: &SigningKey, to_key: &SigningKey, at: u64) -> FriendEnvelope {
    FriendEnvelope::signed(
        from_key,
        EnvelopeKind::FriendRequest,
        &hex_pub(from_key),
        &hex_pub(to_key),
        "world-home",
        None,
        at,
    )
    .unwrap()
}

fn carrier(signer_id: &str, signer_key: &SigningKey, payload: Vec<u8>) -> SignedEnvelope {
    let body = Body {
        domain: FRIEND_ENVELOPE_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: signer_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    SignedEnvelope::sign(body, payload, signer_key).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        2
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
fn friend_commit_closure_error_skips_outbox_and_allows_retry() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let outbox_calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("friend-ob").unwrap(),
        delivered: outbox_calls.clone(),
    }));

    let admission = FriendEnvelopeAdmission::new(pipeline);
    let alice = key(11);
    let bob = key(22);
    let f1 = signed_friend(&alice, &bob, 500);
    let env = carrier("alice", &alice, serde_json::to_vec(&f1).unwrap());
    let op_id = OperationId::new("friend-commit-err-1").unwrap();

    let err = admission
        .admit::<()>(op_id.clone(), &env, &ctx("alice"), |_| {
            Err("transient-friend-store-err".to_string())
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

    let outcome = admission
        .admit(op_id.clone(), &env, &ctx("alice"), |e| Ok(e.id.clone()))
        .unwrap();
    let FriendEnvelopeAdmissionOutcome::Committed { result, .. } = outcome else {
        panic!("expected Committed after transient commit error");
    };
    assert_eq!(result, f1.id);
    assert_eq!(outbox_calls.load(Ordering::SeqCst), 1);
    assert!(ledger.entry(&op_id).is_some());
}
