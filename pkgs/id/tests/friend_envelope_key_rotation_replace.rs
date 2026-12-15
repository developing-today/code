//! Signer key rotation replacement oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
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

#[test]
fn rotating_signer_key_invalidates_old_key_and_admits_new_key() {
    let alice_old = key(11);
    let alice_new = key(19);
    let bob = key(22);

    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", alice_old.verifying_key().to_bytes());
    dir.register("alice", alice_new.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = FriendEnvelopeAdmission::new(pipeline);
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();

    let old_env = carrier(
        "alice",
        &alice_old,
        serde_json::to_vec(&signed_friend(&alice_old, &bob, 700)).unwrap(),
    );
    let new_friend = signed_friend(&alice_new, &bob, 701);
    let new_env = carrier(
        "alice",
        &alice_new,
        serde_json::to_vec(&new_friend).unwrap(),
    );

    let commits = AtomicUsize::new(0);
    let err = admission
        .admit(
            OperationId::new("friend-rot-old").unwrap(),
            &old_env,
            &ctx,
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "gate");
    assert_eq!(err.class(), "signer_binding");
    assert_eq!(commits.load(Ordering::SeqCst), 0);

    let outcome = admission
        .admit(
            OperationId::new("friend-rot-new").unwrap(),
            &new_env,
            &ctx,
            |e| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(e.id.clone())
            },
        )
        .unwrap();
    let FriendEnvelopeAdmissionOutcome::Committed { result, .. } = outcome else {
        panic!("expected Committed for rotated key");
    };
    assert_eq!(result, new_friend.id);
    assert_eq!(commits.load(Ordering::SeqCst), 1);
}
