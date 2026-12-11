//! Durable partial outbox delivery and cross-restart selective retry oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, HookId, OperationId, OutboxEvent,
    OutboxHook, Reauthorizer,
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
        5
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
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("transient-outbox-err".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

fn build_durable_with_hooks(
    dir: &Path,
    h1_count: Arc<AtomicUsize>,
    h2_count: Arc<AtomicUsize>,
    h2_fail: Arc<AtomicBool>,
) -> FriendEnvelopeAdmission {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
        Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("ob-a").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        delivered: h1_count,
    }));
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("ob-b").unwrap(),
        fail: h2_fail,
        delivered: h2_count,
    }));
    FriendEnvelopeAdmission::new(pipeline)
}

#[test]
fn durable_outbox_persists_partial_failure_and_retries_only_failed_hook() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let bob = key(22);
    let friend = signed_friend(&alice, &bob, 300);
    let env = carrier("alice", &alice, serde_json::to_vec(&friend).unwrap());

    let h1_count = Arc::new(AtomicUsize::new(0));
    let h2_count = Arc::new(AtomicUsize::new(0));
    let h2_fail = Arc::new(AtomicBool::new(true));

    {
        let admission = build_durable_with_hooks(
            dir.path(),
            h1_count.clone(),
            h2_count.clone(),
            h2_fail.clone(),
        );
        let outcome = admission
            .admit(
                OperationId::new("friend-ob-op-1").unwrap(),
                &env,
                &ctx("alice"),
                |e| Ok(e.id.clone()),
            )
            .unwrap();
        let FriendEnvelopeAdmissionOutcome::Committed { pending_outbox, .. } = outcome else {
            panic!("expected Committed even with pending outbox hook");
        };
        assert_eq!(pending_outbox, vec![HookId::new("ob-b").unwrap()]);
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 0);
    }

    // Restart with h2 healthy: retry_outbox delivers only ob-b and leaves ob-a at 1.
    h2_fail.store(false, Ordering::SeqCst);
    {
        let restarted =
            build_durable_with_hooks(dir.path(), h1_count.clone(), h2_count.clone(), h2_fail);
        let still_pending = restarted.pipeline().retry_outbox();
        assert!(
            still_pending
                .expect("retry_outbox should succeed")
                .is_empty()
        );
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 1);

        // Subsequent retry_outbox is an idempotent no-op.
        assert!(
            restarted
                .pipeline()
                .retry_outbox()
                .expect("retry_outbox should succeed")
                .is_empty()
        );
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 1);
    }
}
