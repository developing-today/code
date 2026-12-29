//! ABI.md drift audit (20261227-062608, base aa630258c4ad): verified zero ABI drift
//! against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`. Pure safe Rust integration test
//! verifying `FriendEnvelopeAdmission` commits `EnvelopeKind::FriendAccept` envelopes
//! with zero `unsafe` blocks, zero FFI exports, and zero Roc host ABI bindings.
//! Refs #20792, Refs #20785.
//! FriendAccept envelope kind admission oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL,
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

fn signed_friend_kind(
    from_key: &SigningKey,
    to_key: &SigningKey,
    kind: EnvelopeKind,
    request: Option<String>,
    at: u64,
) -> FriendEnvelope {
    FriendEnvelope::signed(
        from_key,
        kind,
        &hex_pub(from_key),
        &hex_pub(to_key),
        "world-home",
        request.as_deref(),
        at,
    )
    .unwrap()
}

fn signed_friend(from_key: &SigningKey, to_key: &SigningKey, at: u64) -> FriendEnvelope {
    signed_friend_kind(from_key, to_key, EnvelopeKind::FriendRequest, None, at)
}

fn carrier_with_domain(
    domain: &str,
    signer_id: &str,
    signer_key: &SigningKey,
    payload: Vec<u8>,
) -> SignedEnvelope {
    let body = Body {
        domain: domain.to_string(),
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

fn carrier(signer_id: &str, signer_key: &SigningKey, payload: Vec<u8>) -> SignedEnvelope {
    carrier_with_domain(FRIEND_ENVELOPE_DOMAIN, signer_id, signer_key, payload)
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate_for_key(k: &SigningKey) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn gate() -> AdmissionGate {
    gate_for_key(&key(11))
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

#[test]
fn friend_accept_envelope_commits_with_reply_reference() {
    let admission = FriendEnvelopeAdmission::new(AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let alice = key(11);
    let bob = key(22);
    let req = signed_friend(&bob, &alice, 206);
    let accept = signed_friend_kind(
        &alice,
        &bob,
        EnvelopeKind::FriendAccept,
        Some(req.id.clone()),
        207,
    );
    let env = carrier("alice", &alice, serde_json::to_vec(&accept).unwrap());

    let FriendEnvelopeAdmissionOutcome::Committed { envelope, .. } = admission
        .admit(
            OperationId::new("fe-accept-1").unwrap(),
            &env,
            &ctx(),
            |decoded| {
                assert_eq!(decoded.kind, EnvelopeKind::FriendAccept);
                assert_eq!(decoded.request.as_deref(), Some(req.id.as_str()));
                Ok(())
            },
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_eq!(envelope.kind, EnvelopeKind::FriendAccept);
    assert_eq!(envelope.request, Some(req.id));
}
