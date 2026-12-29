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
    OperationId, PrepareDecision, PrepareHook, PrepareInput,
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

struct BatchAnnHook {
    id: HookId,
    ns: String,
    count: usize,
}

impl PrepareHook for BatchAnnHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        &self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        let anns = (0..self.count)
            .map(|i| Annotation::new(&self.ns, format!("k-{i}"), vec![1]).unwrap())
            .collect();
        PrepareDecision::Annotate(anns)
    }
}

#[test]
fn pipeline_rejects_when_total_annotations_across_hooks_exceed_budget() {
    let (env, ctx, mut pipeline) = build_env_and_pipeline();
    let full_hooks = MAX_ANNOTATIONS_TOTAL / MAX_ANNOTATIONS_PER_HOOK;
    for idx in 0..full_hooks {
        pipeline.register_prepare(Arc::new(BatchAnnHook {
            id: HookId::new(format!("hook-batch-{idx:02}")).unwrap(),
            ns: format!("ns.batch.{idx:02}"),
            count: MAX_ANNOTATIONS_PER_HOOK,
        }));
    }
    pipeline.register_prepare(Arc::new(BatchAnnHook {
        id: HookId::new("hook-batch-overflow").unwrap(),
        ns: "ns.batch.overflow".to_owned(),
        count: 1,
    }));

    let err = pipeline
        .run(
            OperationId::new("op-total-over").unwrap(),
            &env,
            &ctx,
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "hook_contract");
    assert!(matches!(err, LifecycleRejection::HookContract { .. }));
    let _ = (MAX_ANNOTATION_BYTES_PER_HOOK,);
}
