//! Durable FileOutboxJournal retry-after-restart oracle for FriendEnvelopeAdmission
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

struct ToggleOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}
impl OutboxHook for ToggleOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("outbox unavailable".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

fn build(
    dir: &Path,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
) -> FriendEnvelopeAdmission {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(FileOperationLedger::new(dir.join("ledger"))),
        Arc::new(FileOutboxJournal::new(dir.join("outbox"))),
    );
    pipeline.register_outbox(Arc::new(ToggleOutbox {
        id: HookId::new("dur-ob").unwrap(),
        fail,
        delivered,
    }));
    FriendEnvelopeAdmission::new(pipeline)
}

#[test]
fn durable_pending_outbox_recovers_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let fail = Arc::new(AtomicBool::new(true));
    let delivered = Arc::new(AtomicUsize::new(0));
    let alice = key(11);
    let bob = key(22);
    let env = carrier(
        "alice",
        &alice,
        serde_json::to_vec(&signed_friend(&alice, &bob, 402)).unwrap(),
    );

    {
        let admission = build(dir.path(), fail.clone(), delivered.clone());
        let FriendEnvelopeAdmissionOutcome::Committed { pending_outbox, .. } = admission
            .admit(OperationId::new("fe-dob-1").unwrap(), &env, &ctx(), |_| {
                Ok(())
            })
            .unwrap()
        else {
            panic!("expected Committed");
        };
        assert_eq!(pending_outbox.len(), 1);
        assert_eq!(delivered.load(Ordering::SeqCst), 0);
    }

    fail.store(false, Ordering::SeqCst);
    {
        let restarted = build(dir.path(), fail.clone(), delivered.clone());
        assert!(restarted.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(delivered.load(Ordering::SeqCst), 1);
    }

    {
        let third = build(dir.path(), fail, delivered.clone());
        assert!(third.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(delivered.load(Ordering::SeqCst), 1);
    }
}
