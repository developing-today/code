#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::admission_gate::AdmissionReceipt;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, PayloadId};
use id_store::admission::{
    Annotation, FileOutboxJournal, HookId, OperationId, OutboxEvent, OutboxJournal, PendingDelivery,
};

fn sample_pending(
    event_id: &str,
    hook: &str,
    op: &str,
    attempts: u32,
    err: &str,
) -> PendingDelivery {
    let payload = b"outbox-payload".to_vec();
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let envelope_id = EnvelopeId::from_content_id(
        ContentId::of_bytes(HashProfile::RawBlake3_256, event_id.as_bytes()).unwrap(),
    );
    let receipt = AdmissionReceipt::from_recorded(
        envelope_id,
        payload_id,
        "alice".to_owned(),
        "tenant-a".to_owned(),
        payload.len() as u64,
    );
    let hook_id = HookId::new(hook).unwrap();
    let operation_id = OperationId::new(op).unwrap();
    PendingDelivery {
        event_id: event_id.to_owned(),
        hook_id,
        event: OutboxEvent {
            event_id: event_id.to_owned(),
            operation_id,
            envelope_id,
            receipt,
            annotations: vec![Annotation::new("hook.ns", "k", b"val".to_vec()).unwrap()],
        },
        last_error: err.to_owned(),
        attempts,
    }
}

#[test]
fn file_outbox_clear_absent_key_does_not_create_file_or_drop_other_entries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("noop.outbox");
    let journal = FileOutboxJournal::new(&path);
    let absent_hook = HookId::new("hook-absent").unwrap();

    journal.clear("ev-absent", &absent_hook);
    assert!(
        !path.exists(),
        "clearing absent key on missing log must be a no-op"
    );

    journal.record_pending(sample_pending("ev-keep", "hook-keep", "op-k", 1, "err"));
    journal.clear("ev-absent", &absent_hook);
    let pending = journal.pending().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].event_id, "ev-keep");
}
