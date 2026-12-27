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
fn file_outbox_pending_returns_deterministic_key_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("order.outbox");
    let journal = FileOutboxJournal::new(&path);

    journal.record_pending(sample_pending("ev-b", "hook-2", "op-1", 1, "e"));
    journal.record_pending(sample_pending("ev-a", "hook-2", "op-2", 1, "e"));
    journal.record_pending(sample_pending("ev-a", "hook-1", "op-3", 1, "e"));

    let keys: Vec<(String, String)> = journal
        .pending()
        .unwrap()
        .into_iter()
        .map(|p| (p.event_id, p.hook_id.as_str().to_owned()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("ev-a".to_owned(), "hook-1".to_owned()),
            ("ev-a".to_owned(), "hook-2".to_owned()),
            ("ev-b".to_owned(), "hook-2".to_owned()),
        ]
    );
}
