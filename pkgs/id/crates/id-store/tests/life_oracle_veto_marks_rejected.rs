#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger,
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

fn signed_env(seed: u8, payload: &[u8]) -> (SigningKey, Envelope) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let body = Body {
        domain: "id/atlas".to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let env = Envelope::sign(body, payload.to_vec(), &key).unwrap();
    (key, env)
}

fn pipeline_for(
    key: &SigningKey,
) -> (
    AdmissionContext,
    Arc<MemoryOperationLedger>,
    AdmissionPipeline,
) {
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting(["id/atlas".to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::clone(&ledger) as Arc<dyn OperationLedger>,
        Arc::new(MemoryOutboxJournal::new()),
    );
    (ctx, ledger, pipeline)
}

use id_store::admission::{
    HookId, LifecycleRejection, OpState, PrepareDecision, PrepareHook, PrepareInput,
};
use std::sync::atomic::{AtomicBool, Ordering};

struct VetoHook {
    id: HookId,
}

impl PrepareHook for VetoHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "hook.veto"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Veto {
            reason: "policy block".to_owned(),
        }
    }
}

#[test]
fn prepare_veto_records_rejected_and_skips_commit() {
    let (key, env) = signed_env(5, b"veto-check");
    let (ctx, ledger, mut pipeline) = pipeline_for(&key);
    pipeline.register_prepare(Arc::new(VetoHook {
        id: HookId::new("hook-veto-1").unwrap(),
    }));
    let op = OperationId::new("op-life-veto-1").unwrap();
    let committed = AtomicBool::new(false);

    let err = pipeline
        .run(op.clone(), &env, &ctx, |_| {
            committed.store(true, Ordering::SeqCst);
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "vetoed");
    assert!(matches!(err, LifecycleRejection::Vetoed { .. }));
    assert!(!committed.load(Ordering::SeqCst));
    assert_eq!(ledger.entry(&op).unwrap().state, OpState::Rejected);
}
