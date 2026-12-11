//! Cross-hook total annotation budget oracle for MetaProtocolAdmission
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
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL,
    MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate_for_key(k: &SigningKey) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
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

struct BatchAnnPrepare {
    id: HookId,
    ns: String,
    count: usize,
}

impl PrepareHook for BatchAnnPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        &self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        let anns = (0..self.count)
            .map(|i| Annotation::new(self.ns.clone(), format!("k{i}"), vec![1u8]).unwrap())
            .collect();
        PrepareDecision::Annotate(anns)
    }
}

#[test]
fn meta_total_annotation_budget_admits_exact_and_rejects_overflow() {
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );

    let hooks_needed = MAX_ANNOTATIONS_TOTAL / MAX_ANNOTATIONS_PER_HOOK;
    let mut exact_pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for i in 0..hooks_needed {
        exact_pipeline.register_prepare(Arc::new(BatchAnnPrepare {
            id: HookId::new(format!("h{i:02}")).unwrap(),
            ns: format!("ns/h{i:02}"),
            count: MAX_ANNOTATIONS_PER_HOOK,
        }));
    }
    let exact = MetaProtocolAdmission::new(exact_pipeline);
    let MetaProtocolAdmissionOutcome::Committed { annotations, .. } = exact
        .admit_request(OperationId::new("mp-tot-ok").unwrap(), &env, &ctx(), |_| {
            Ok(())
        })
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), MAX_ANNOTATIONS_TOTAL);

    let ledger_over = Arc::new(MemoryOperationLedger::new());
    let mut over_pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger_over.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for i in 0..hooks_needed {
        over_pipeline.register_prepare(Arc::new(BatchAnnPrepare {
            id: HookId::new(format!("h{i:02}")).unwrap(),
            ns: format!("ns/h{i:02}"),
            count: MAX_ANNOTATIONS_PER_HOOK,
        }));
    }
    over_pipeline.register_prepare(Arc::new(BatchAnnPrepare {
        id: HookId::new("h99").unwrap(),
        ns: "ns/h99".to_string(),
        count: 1,
    }));
    let over = MetaProtocolAdmission::new(over_pipeline);
    let op_over = OperationId::new("mp-tot-over").unwrap();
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
    // per the production contract (merged sibling
    // friend_envelope_total_ann_budget.rs asserts exactly this).
    let entry = ledger_over
        .entry(&op_over)
        .expect("refused operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);
}
