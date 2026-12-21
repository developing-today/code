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
    HookId, OpState, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput,
};
use std::sync::atomic::{AtomicBool, Ordering};

struct ToggleVeto {
    id: HookId,
    veto: Arc<AtomicBool>,
}

impl PrepareHook for ToggleVeto {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "hook.toggle"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        if self.veto.load(Ordering::SeqCst) {
            PrepareDecision::Veto {
                reason: "temporary hold".to_owned(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

#[test]
fn retry_after_veto_starts_fresh_and_commits_once_unblocked() {
    let (key, env) = signed_env(6, b"veto-retry");
    let (ctx, ledger, mut pipeline) = pipeline_for(&key);
    let veto = Arc::new(AtomicBool::new(true));
    pipeline.register_prepare(Arc::new(ToggleVeto {
        id: HookId::new("hook-toggle-1").unwrap(),
        veto: Arc::clone(&veto),
    }));
    let op = OperationId::new("op-life-veto-retry-1").unwrap();

    assert!(pipeline.run(op.clone(), &env, &ctx, |_| Ok(())).is_err());
    assert_eq!(ledger.entry(&op).unwrap().state, OpState::Rejected);

    veto.store(false, Ordering::SeqCst);
    let outcome = pipeline.run(op.clone(), &env, &ctx, |_| Ok(())).unwrap();
    assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
    assert_eq!(ledger.entry(&op).unwrap().state, OpState::Committed);
}
