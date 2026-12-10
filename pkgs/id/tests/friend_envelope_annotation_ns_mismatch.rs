//! Annotation namespace isolation and ordering oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OpState,
    OperationId, OperationLedger, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

struct AnnotatingPrepare {
    id: HookId,
    registered_ns: &'static str,
    emitted_ns: &'static str,
    key: &'static str,
    val: &'static [u8],
}

impl PrepareHook for AnnotatingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.registered_ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new(self.emitted_ns, self.key, self.val.to_vec()).unwrap(),
        ])
    }
}

#[test]
fn foreign_annotation_namespace_refused_before_commit() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("bad-ns").unwrap(),
        registered_ns: "ns/own",
        emitted_ns: "ns/foreign",
        key: "tag",
        val: b"spoofed",
    }));

    let admission = FriendEnvelopeAdmission::new(pipeline);
    let alice = key(11);
    let bob = key(22);
    let env = carrier(
        "alice",
        &alice,
        serde_json::to_vec(&signed_friend(&alice, &bob, 400)).unwrap(),
    );
    let op_id = OperationId::new("friend-bad-ns-1").unwrap();
    let commits = AtomicUsize::new(0);
    let err = admission
        .admit(op_id.clone(), &env, &ctx("alice"), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "hook_contract");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    // The pipeline records the operation in the ledger before prepare
    // hooks run; a hook-contract refusal aborts before commit without
    // rejecting the operation, so the entry rests Admitted (resumable),
    // per the production contract in id-store's admission pipeline.
    let entry = ledger
        .entry(&op_id)
        .expect("refused operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);
}

#[test]
fn valid_multi_namespace_annotations_preserved_in_hook_order() {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("h2").unwrap(),
        registered_ns: "ns/two",
        emitted_ns: "ns/two",
        key: "k2",
        val: b"v2",
    }));
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("h1").unwrap(),
        registered_ns: "ns/one",
        emitted_ns: "ns/one",
        key: "k1",
        val: b"v1",
    }));

    let admission = FriendEnvelopeAdmission::new(pipeline);
    let alice = key(11);
    let bob = key(22);
    let env = carrier(
        "alice",
        &alice,
        serde_json::to_vec(&signed_friend(&alice, &bob, 401)).unwrap(),
    );
    let outcome = admission
        .admit(
            OperationId::new("friend-good-ns-1").unwrap(),
            &env,
            &ctx("alice"),
            |_| Ok(()),
        )
        .unwrap();
    let FriendEnvelopeAdmissionOutcome::Committed { annotations, .. } = outcome else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), 2);
    assert_eq!(annotations[0].namespace(), "ns/one");
    assert_eq!(annotations[0].key(), "k1");
    assert_eq!(annotations[0].value(), b"v1");
    assert_eq!(annotations[1].namespace(), "ns/two");
    assert_eq!(annotations[1].key(), "k2");
    assert_eq!(annotations[1].value(), b"v2");
}
