#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::admission_gate::AdmissionReceipt;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, PayloadId};
use id_store::admission::{
    HookId, MemoryOutboxJournal, OperationId, OutboxEvent, OutboxJournal, PendingDelivery,
};

fn pending_item(ev: &str, hook: &str) -> PendingDelivery {
    let env_id = EnvelopeId::from_content_id(
        ContentId::of_bytes(HashProfile::RawBlake3_256, ev.as_bytes()).unwrap(),
    );
    let pay_id = PayloadId::of(HashProfile::RawBlake3_256, b"p").unwrap();
    PendingDelivery {
        event_id: ev.to_owned(),
        hook_id: HookId::new(hook).unwrap(),
        event: OutboxEvent {
            event_id: ev.to_owned(),
            operation_id: OperationId::new("op-1").unwrap(),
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
        last_error: "err".to_owned(),
        attempts: 1,
    }
}

#[test]
fn memory_outbox_journal_orders_and_clears_entries() {
    let journal = MemoryOutboxJournal::new();
    journal.record_pending(pending_item("ev-2", "h-b"));
    journal.record_pending(pending_item("ev-1", "h-a"));

    let keys: Vec<String> = journal
        .pending()
        .unwrap()
        .into_iter()
        .map(|p| p.event_id)
        .collect();
    assert_eq!(keys, vec!["ev-1".to_owned(), "ev-2".to_owned()]);

    journal.clear("ev-1", &HookId::new("h-a").unwrap());
    let remaining = journal.pending().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].event_id, "ev-2");
}
