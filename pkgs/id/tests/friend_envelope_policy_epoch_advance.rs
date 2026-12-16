//! Advancing policy-epoch tracking oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct DynamicEpochReauth(Arc<AtomicU64>);

impl Reauthorizer for DynamicEpochReauth {
    fn policy_epoch(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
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
fn advancing_policy_epoch_recorded_per_commit() {
    let epoch = Arc::new(AtomicU64::new(1));
    let pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(DynamicEpochReauth(epoch.clone())),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = FriendEnvelopeAdmission::new(pipeline);
    let alice = key(11);
    let bob = key(22);
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();

    for expected_epoch in [1u64, 2, 5] {
        epoch.store(expected_epoch, Ordering::SeqCst);
        let friend = signed_friend(&alice, &bob, 800 + expected_epoch);
        let env = carrier("alice", &alice, serde_json::to_vec(&friend).unwrap());
        let outcome = admission
            .admit(
                OperationId::new(format!("friend-epoch-{expected_epoch}")).unwrap(),
                &env,
                &ctx,
                |_| Ok(()),
            )
            .unwrap();
        let FriendEnvelopeAdmissionOutcome::Committed { policy_epoch, .. } = outcome else {
            panic!("expected Committed for epoch {expected_epoch}");
        };
        assert_eq!(policy_epoch, expected_epoch);
    }
}
