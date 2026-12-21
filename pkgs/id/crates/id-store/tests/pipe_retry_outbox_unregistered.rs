#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_core::admission_gate::{
    AdmissionGate, AdmissionReceipt, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, PayloadId};
use id_store::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxJournal, PendingDelivery,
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

#[test]
fn retry_outbox_preserves_delivery_when_hook_not_registered() {
    let journal = Arc::new(MemoryOutboxJournal::new());
    let env_id = EnvelopeId::from_content_id(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"unreg").unwrap(),
    );
    let pay_id = PayloadId::of(HashProfile::RawBlake3_256, b"p").unwrap();
    let missing_hook = HookId::new("hook-missing").unwrap();
    journal.record_pending(PendingDelivery {
        event_id: "ev-unreg".to_owned(),
        hook_id: missing_hook.clone(),
        event: OutboxEvent {
            event_id: "ev-unreg".to_owned(),
            operation_id: OperationId::new("op-u1").unwrap(),
            envelope_id: env_id,
            receipt: AdmissionReceipt::from_recorded(
                env_id,
                pay_id,
                "alice".to_owned(),
                "tenant-a".to_owned(),
                1,
            ),
            annotations: Vec::new(),
        },
        last_error: "prior".to_owned(),
        attempts: 1,
    });

    let gate = AdmissionGate::new(
        GatePolicy::admitting(["id/atlas".to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::clone(&journal) as Arc<dyn OutboxJournal>,
    );

    let still_pending = pipeline.retry_outbox().unwrap();
    assert_eq!(still_pending, vec![missing_hook]);
    assert_eq!(journal.pending().unwrap().len(), 1);
}
