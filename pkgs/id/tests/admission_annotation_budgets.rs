//! Prepare-hook annotation count and byte budget oracles
//! (`MAX_ANNOTATIONS_PER_HOOK`, `MAX_ANNOTATION_BYTES_PER_HOOK`,
//! `MAX_ANNOTATIONS_TOTAL`; issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, PipelineOutcome, PrepareDecision,
    PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/budgets/test";

struct AlwaysOk;
impl Reauthorizer for AlwaysOk {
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

struct EmitHook {
    id: HookId,
    ns: String,
    count: usize,
    value_len: usize,
}

impl PrepareHook for EmitHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        &self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        let anns = (0..self.count)
            .map(|i| {
                Annotation::new(&self.ns, format!("k{i}"), vec![b'x'; self.value_len]).unwrap()
            })
            .collect();
        PrepareDecision::Annotate(anns)
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap()
}

fn carrier(payload: &[u8]) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), &k).unwrap()
}

#[test]
fn per_hook_count_and_byte_limits_are_enforced_at_exact_boundaries() {
    // Exact per-hook count limit succeeds.
    let mut p_ok = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p_ok.register_prepare(Arc::new(EmitHook {
        id: HookId::new("h1").unwrap(),
        ns: "ns/h1".to_string(),
        count: MAX_ANNOTATIONS_PER_HOOK,
        value_len: 1,
    }));
    let out = p_ok
        .run(
            OperationId::new("op-ok").unwrap(),
            &carrier(b"a"),
            &ctx(),
            |_| Ok(()),
        )
        .unwrap();
    let PipelineOutcome::Committed { annotations, .. } = out else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), MAX_ANNOTATIONS_PER_HOOK);

    // Count limit + 1 is rejected at prepare without running commit.
    let mut p_over = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p_over.register_prepare(Arc::new(EmitHook {
        id: HookId::new("h1").unwrap(),
        ns: "ns/h1".to_string(),
        count: MAX_ANNOTATIONS_PER_HOOK + 1,
        value_len: 1,
    }));
    let commits = AtomicUsize::new(0);
    let err = p_over
        .run(
            OperationId::new("op-over").unwrap(),
            &carrier(b"a"),
            &ctx(),
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(commits.load(Ordering::SeqCst), 0);

    // Byte limit + 1 in a single annotation is rejected at prepare.
    let mut p_bytes = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p_bytes.register_prepare(Arc::new(EmitHook {
        id: HookId::new("h1").unwrap(),
        ns: "ns/h1".to_string(),
        count: 1,
        value_len: MAX_ANNOTATION_BYTES_PER_HOOK + 1,
    }));
    let err_b = p_bytes
        .run(
            OperationId::new("op-bytes").unwrap(),
            &carrier(b"a"),
            &ctx(),
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err_b.stage(), "prepare");
}
