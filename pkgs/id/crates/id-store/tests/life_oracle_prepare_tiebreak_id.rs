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

use id_store::admission::{HookId, PrepareDecision, PrepareHook, PrepareInput};
use std::sync::Mutex;

struct TiePrepare {
    id: HookId,
    log: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for TiePrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.id.as_str()
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.log.lock().unwrap().push(self.id.as_str().to_owned());
        PrepareDecision::Proceed
    }
}

#[test]
fn equal_priority_prepare_hooks_tiebreak_lexicographically_by_id() {
    let (key, env) = signed_env(8, b"tiebreak");
    let (ctx, _ledger, mut pipeline) = pipeline_for(&key);
    let log = Arc::new(Mutex::new(Vec::new()));

    pipeline.register_prepare(Arc::new(TiePrepare {
        id: HookId::new("hook-c").unwrap(),
        log: Arc::clone(&log),
    }));
    pipeline.register_prepare(Arc::new(TiePrepare {
        id: HookId::new("hook-a").unwrap(),
        log: Arc::clone(&log),
    }));
    pipeline.register_prepare(Arc::new(TiePrepare {
        id: HookId::new("hook-b").unwrap(),
        log: Arc::clone(&log),
    }));

    pipeline
        .run(
            OperationId::new("op-tie-1").unwrap(),
            &env,
            &ctx,
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            "hook-a".to_owned(),
            "hook-b".to_owned(),
            "hook-c".to_owned()
        ]
    );
}
