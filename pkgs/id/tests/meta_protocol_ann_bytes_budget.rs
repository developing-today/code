//! Per-hook annotation byte-budget oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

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
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier_full(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    subject: Option<ContentId>,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: TENANT_A.to_string(),
        subject,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    carrier_full(META_PROTOCOL_DOMAIN, signer, k, None, payload)
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn gate_with_budget(max_bytes: u64) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]).with_max_payload_bytes(max_bytes),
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
fn meta_annotation_bytes_over_budget_rejected_and_exact_limit_admitted() {
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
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
    let over = MetaProtocolAdmission::new(over_pipeline);
    let op_over = OperationId::new("mp-ann-bytes-over").unwrap();
    let commits = AtomicUsize::new(0);
    let err = over
        .admit_request(op_over.clone(), &env, &ctx(), |_| {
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
    let exact = MetaProtocolAdmission::new(exact_pipeline);
    let MetaProtocolAdmissionOutcome::Committed { annotations, .. } = exact
        .admit_request(
            OperationId::new("mp-ann-bytes-ok").unwrap(),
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
