//! Per-hook annotation byte-budget oracle for FriendEnvelopeAdmission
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
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK,
    MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::{ContentId, HashProfile};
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

fn carrier_with_subject(
    signer_id: &str,
    signer_key: &SigningKey,
    subject: Option<ContentId>,
    payload: Vec<u8>,
) -> SignedEnvelope {
    let body = Body {
        domain: FRIEND_ENVELOPE_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject,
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
    carrier_with_subject(signer_id, signer_key, None, payload)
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

fn gate_with_budget(max_bytes: u64) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()])
            .with_max_payload_bytes(max_bytes),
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
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct BytesAnnPrepare {
    id: HookId,
    ns: &'static str,
    byte_len: usize,
}

impl PrepareHook for BytesAnnPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new(self.ns, "blob", vec![0xabu8; self.byte_len]).unwrap(),
        ])
    }
}

#[test]
fn annotation_bytes_over_budget_rejected_and_exact_limit_admitted() {
    let alice = key(11);
    let bob = key(22);
    let env = carrier(
        "alice",
        &alice,
        serde_json::to_vec(&signed_friend(&alice, &bob, 104)).unwrap(),
    );

    let ledger_over = Arc::new(MemoryOperationLedger::new());
    let mut over_pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger_over.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    over_pipeline.register_prepare(Arc::new(BytesAnnPrepare {
        id: HookId::new("over-bytes").unwrap(),
        ns: "ns/bytes",
        byte_len: MAX_ANNOTATION_BYTES_PER_HOOK + 1,
    }));
    let over = FriendEnvelopeAdmission::new(over_pipeline);
    let op_over = OperationId::new("fe-ann-bytes-over").unwrap();
    let commits = AtomicUsize::new(0);
    let err = over
        .admit(op_over.clone(), &env, &ctx(), |_| {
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
    let entry = ledger_over
        .entry(&op_over)
        .expect("refused operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);

    let mut exact_pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    exact_pipeline.register_prepare(Arc::new(BytesAnnPrepare {
        id: HookId::new("exact-bytes").unwrap(),
        ns: "ns/bytes",
        byte_len: MAX_ANNOTATION_BYTES_PER_HOOK,
    }));
    let exact = FriendEnvelopeAdmission::new(exact_pipeline);
    let FriendEnvelopeAdmissionOutcome::Committed { annotations, .. } = exact
        .admit(
            OperationId::new("fe-ann-bytes-ok").unwrap(),
            &env,
            &ctx(),
            |_| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), 1);
    assert_eq!(annotations[0].value().len(), MAX_ANNOTATION_BYTES_PER_HOOK);
}
