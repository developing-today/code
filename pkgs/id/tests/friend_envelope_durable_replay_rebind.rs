//! Durable cross-restart replay and rebind oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{OperationId, Reauthorizer};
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
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        4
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
fn durable_friend_envelope_replays_and_refuses_rebind_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let bob = key(22);

    let f1 = signed_friend(&alice, &bob, 100);
    let f2 = signed_friend(&alice, &bob, 200);
    let env1 = carrier("alice", &alice, serde_json::to_vec(&f1).unwrap());
    let env2 = carrier("alice", &alice, serde_json::to_vec(&f2).unwrap());
    let op_id = OperationId::new("friend-dur-op-1").unwrap();

    let commits = AtomicUsize::new(0);
    let first_receipt = {
        let admission =
            FriendEnvelopeAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        let outcome = admission
            .admit(op_id.clone(), &env1, &ctx("alice"), |e| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(e.id.clone())
            })
            .unwrap();
        let FriendEnvelopeAdmissionOutcome::Committed {
            receipt,
            policy_epoch,
            result,
            ..
        } = outcome
        else {
            panic!("expected Committed on first durable run");
        };
        assert_eq!(policy_epoch, 4);
        assert_eq!(result, f1.id);
        receipt
    };
    assert_eq!(commits.load(Ordering::SeqCst), 1);

    // Fresh adapter instance after restart replays as AlreadyCommitted without committing again.
    {
        let restarted =
            FriendEnvelopeAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        let replayed = restarted
            .admit(op_id.clone(), &env1, &ctx("alice"), |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(String::new())
            })
            .unwrap();
        let FriendEnvelopeAdmissionOutcome::AlreadyCommitted { receipt } = replayed else {
            panic!("expected AlreadyCommitted after restart");
        };
        assert_eq!(receipt.envelope_id(), first_receipt.envelope_id());
        assert_eq!(commits.load(Ordering::SeqCst), 1);

        // Rebinding the persisted OperationId to a different payload fails closed.
        let err = restarted
            .admit(op_id, &env2, &ctx("alice"), |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.stage(), "replay");
        assert_eq!(err.class(), "replay");
        assert_eq!(commits.load(Ordering::SeqCst), 1);
    }
}
