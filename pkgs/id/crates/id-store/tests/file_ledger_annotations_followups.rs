#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::admission_gate::AdmissionReceipt;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, PayloadId};
use id_store::admission::{
    Annotation, FileOperationLedger, LedgerEntry, OpState, OperationId, OperationLedger,
};

fn sample_entry(tag: u8, state: OpState) -> LedgerEntry {
    let payload = vec![tag; 16];
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let envelope_id = EnvelopeId::from_content_id(
        ContentId::of_bytes(HashProfile::RawBlake3_256, &[tag, tag.wrapping_add(1)]).unwrap(),
    );
    let receipt = AdmissionReceipt::from_recorded(
        envelope_id,
        payload_id,
        format!("signer-{tag}"),
        format!("tenant-{tag}"),
        payload.len() as u64,
    );
    LedgerEntry {
        envelope_id,
        receipt,
        annotations: Vec::new(),
        prepare_cursor: 0,
        follow_ups: Vec::new(),
        state,
    }
}

#[test]
fn file_ledger_preserves_annotations_and_prepare_cursor_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ann.ledger");
    let op = OperationId::new("op-ann-1").unwrap();

    let mut entry = sample_entry(6, OpState::Admitted);
    entry.prepare_cursor = 2;
    entry
        .annotations
        .push(Annotation::new("hook.audit", "digest", vec![0x00, 0x0a, 0xff, 0x42]).unwrap());
    entry
        .annotations
        .push(Annotation::new("hook.audit", "note", b"checked".to_vec()).unwrap());

    let writer = FileOperationLedger::new(&path);
    writer.record(op.clone(), entry);

    let reader = FileOperationLedger::new(&path);
    let loaded = reader.entry(&op).unwrap();
    assert_eq!(loaded.prepare_cursor, 2);
    assert_eq!(loaded.annotations.len(), 2);
    assert_eq!(loaded.annotations[0].namespace(), "hook.audit");
    assert_eq!(loaded.annotations[0].key(), "digest");
    assert_eq!(loaded.annotations[0].value(), &[0x00, 0x0a, 0xff, 0x42]);
    assert_eq!(loaded.annotations[1].value(), b"checked");
}
