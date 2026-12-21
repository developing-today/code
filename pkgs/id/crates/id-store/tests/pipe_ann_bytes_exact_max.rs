#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, HookId, LifecycleRejection, MAX_ANNOTATION_BYTES_PER_HOOK,
    MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput,
};

struct AllowReauth;

impl id_store::admission::Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        1
    }

    fn reauthorize(
        &self,
        _receipt: &id_core::admission_gate::AdmissionReceipt,
        _context: &id_core::admission_gate::AdmissionContext,
    ) -> Result<(), id_core::admission_gate::AdmissionRejection> {
        Ok(())
    }
}

fn build_env_and_pipeline() -> (Envelope, AdmissionContext, AdmissionPipeline) {
    let key = SigningKey::from_bytes(&[28_u8; 32]);
    let payload = b"batch28-payload".to_vec();
    let body = Body {
        domain: "id/atlas".to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let env = Envelope::sign(body, payload, &key).unwrap();
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting(["id/atlas".to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    (env, ctx, pipeline)
}

struct ExactBytesHook {
    id: HookId,
}

impl PrepareHook for ExactBytesHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "hook.exactbytes"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        let ann = Annotation::new(
            "hook.exactbytes",
            "blob",
            vec![0x55_u8; MAX_ANNOTATION_BYTES_PER_HOOK],
        )
        .unwrap();
        PrepareDecision::Annotate(vec![ann])
    }
}

#[test]
fn pipeline_accepts_exact_per_hook_annotation_byte_budget() {
    let (env, ctx, mut pipeline) = build_env_and_pipeline();
    pipeline.register_prepare(Arc::new(ExactBytesHook {
        id: HookId::new("hook-exact-bytes").unwrap(),
    }));
    let outcome = pipeline
        .run(OperationId::new("op-exact-b").unwrap(), &env, &ctx, |_| {
            Ok(())
        })
        .unwrap();
    assert!(matches!(
        outcome,
        PipelineOutcome::Committed { ref annotations, .. }
            if annotations.len() == 1 && annotations[0].value().len() == MAX_ANNOTATION_BYTES_PER_HOOK
    ));
    let _ = (
        MAX_ANNOTATIONS_PER_HOOK,
        MAX_ANNOTATIONS_TOTAL,
        LifecycleRejection::CommitFailed {
            problem: String::new(),
        },
    );
}
