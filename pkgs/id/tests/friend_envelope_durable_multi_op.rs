//! 6-op durable restart mixed replay/new/rebind oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).
//!
//! ABI drift audit (`2026-12-26T04:04:50Z`): Rust-only durable multi-op admission test with no C FFI
//! exports or Roc host shims; verified free of drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

struct AllowReauth;

impl Reauthorizer for AllowReauth {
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

#[test]
fn durable_multi_op_survives_restart_with_mixed_replay_new_and_rebind() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let bob = key(22);
    let envs: Vec<SignedEnvelope> = (0u64..6)
        .map(|i| {
            carrier(
                "alice",
                &alice,
                serde_json::to_vec(&signed_friend(&alice, &bob, 100 + i)).unwrap(),
            )
        })
        .collect();
    let commits = AtomicUsize::new(0);

    {
        let admission = FriendEnvelopeAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        for (i, env) in envs.iter().take(4).enumerate() {
            let out = admission
                .admit(
                    OperationId::new(format!("fe-mop-{i}")).unwrap(),
                    env,
                    &ctx(),
                    |_| {
                        commits.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    },
                )
                .unwrap();
            assert!(matches!(
                out,
                FriendEnvelopeAdmissionOutcome::Committed { .. }
            ));
        }
    }
    assert_eq!(commits.load(Ordering::SeqCst), 4);

    {
        let restarted = FriendEnvelopeAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        // Replay ops 0..4 -> AlreadyCommitted
        for (i, env) in envs.iter().take(4).enumerate() {
            let out = restarted
                .admit(
                    OperationId::new(format!("fe-mop-{i}")).unwrap(),
                    env,
                    &ctx(),
                    |_| {
                        commits.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    },
                )
                .unwrap();
            assert!(matches!(
                out,
                FriendEnvelopeAdmissionOutcome::AlreadyCommitted { .. }
            ));
        }
        // New ops 4..6 -> Committed
        for (i, env) in envs.iter().enumerate().skip(4) {
            let out = restarted
                .admit(
                    OperationId::new(format!("fe-mop-{i}")).unwrap(),
                    env,
                    &ctx(),
                    |_| {
                        commits.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    },
                )
                .unwrap();
            assert!(matches!(
                out,
                FriendEnvelopeAdmissionOutcome::Committed { .. }
            ));
        }
        // Rebind op 0 with env 5 -> replay error
        let err = restarted
            .admit(
                OperationId::new("fe-mop-0").unwrap(),
                &envs[5],
                &ctx(),
                |_| Ok(()),
            )
            .unwrap_err();
        assert_eq!(err.class(), "replay");
    }
    assert_eq!(commits.load(Ordering::SeqCst), 6);
}
