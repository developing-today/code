#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, OutboxJournal, PipelineOutcome,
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

struct FlakyOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
}

impl OutboxHook for FlakyOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("down".to_owned())
        } else {
            Ok(())
        }
    }
}

#[test]
fn retry_outbox_clears_pending_delivery_when_hook_recovers() {
    let key = SigningKey::from_bytes(&[31_u8; 32]);
    let payload = b"retry-ok".to_vec();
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
    let journal = Arc::new(MemoryOutboxJournal::new());
    let mut pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::clone(&journal) as Arc<dyn OutboxJournal>,
    );
    let fail = Arc::new(AtomicBool::new(true));
    pipeline.register_outbox(Arc::new(FlakyOutbox {
        id: HookId::new("outbox-flaky").unwrap(),
        fail: Arc::clone(&fail),
    }));

    let outcome = pipeline
        .run(OperationId::new("op-flaky-1").unwrap(), &env, &ctx, |_| {
            Ok(())
        })
        .unwrap();
    assert!(matches!(
        outcome,
        PipelineOutcome::Committed { ref pending_outbox, .. } if pending_outbox.len() == 1
    ));

    fail.store(false, Ordering::SeqCst);
    let still_pending = pipeline.retry_outbox().unwrap();
    assert!(still_pending.is_empty());
    assert!(journal.pending().unwrap().is_empty());
}
