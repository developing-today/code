//! Commit-retry prepare-cursor resume oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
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

fn default_policy_gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(GatePolicy::default(), dir, ScopeBindingAuthorizer)
}

struct AllowReauth;
impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        1
    }
    fn reauthorize(
        &self,
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct CountPrepare(HookId, Arc<AtomicUsize>);
impl PrepareHook for CountPrepare {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/cp"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.1.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Annotate(vec![Annotation::new("ns/cp", "ok", b"1".to_vec()).unwrap()])
    }
}

struct CountReauth(Arc<AtomicUsize>);
impl Reauthorizer for CountReauth {
    fn policy_epoch(&self) -> u64 {
        1
    }
    fn reauthorize(
        &self,
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

struct CountOutbox(HookId, Arc<AtomicUsize>);
impl OutboxHook for CountOutbox {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.1.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn retry_after_commit_failure_resumes_past_prepare_and_reauthorizes() {
    let prep_runs = Arc::new(AtomicUsize::new(0));
    let reauth_runs = Arc::new(AtomicUsize::new(0));
    let ob_runs = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(CountReauth(reauth_runs.clone())),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(CountPrepare(
        HookId::new("cp1").unwrap(),
        prep_runs.clone(),
    )));
    pipeline.register_outbox(Arc::new(CountOutbox(
        HookId::new("ob1").unwrap(),
        ob_runs.clone(),
    )));
    let admission = FriendEnvelopeAdmission::new(pipeline);

    let alice = key(11);
    let bob = key(22);
    let env = carrier(
        "alice",
        &alice,
        serde_json::to_vec(&signed_friend(&alice, &bob, 406)).unwrap(),
    );
    let op_id = OperationId::new("fe-rc-1").unwrap();

    let err = admission
        .admit(op_id.clone(), &env, &ctx(), |_| {
            Err::<(), _>("boom".to_string())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "commit");
    assert_eq!(prep_runs.load(Ordering::SeqCst), 1);
    assert_eq!(reauth_runs.load(Ordering::SeqCst), 1);
    assert_eq!(ob_runs.load(Ordering::SeqCst), 0);

    assert!(matches!(
        admission.admit(op_id, &env, &ctx(), |_| Ok(())).unwrap(),
        FriendEnvelopeAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(prep_runs.load(Ordering::SeqCst), 1);
    assert_eq!(reauth_runs.load(Ordering::SeqCst), 2);
    assert_eq!(ob_runs.load(Ordering::SeqCst), 1);
}
