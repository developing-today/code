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
fn file_ledger_record_roundtrips_all_receipt_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("roundtrip.ledger");
    let ledger = FileOperationLedger::new(&path);
    let op = OperationId::new("op-rt-1").unwrap();
    let entry = sample_entry(7, OpState::Admitted);
    ledger.record(op.clone(), entry.clone());

    let loaded = ledger.entry(&op).unwrap();
    assert_eq!(loaded.envelope_id, entry.envelope_id);
    assert_eq!(loaded.receipt.payload_id(), entry.receipt.payload_id());
    assert_eq!(loaded.receipt.signer_id(), "signer-7");
    assert_eq!(loaded.receipt.tenant_scope(), "tenant-7");
    assert_eq!(loaded.receipt.payload_length(), 16);
    assert_eq!(loaded.prepare_cursor, 0);
    assert_eq!(loaded.state, OpState::Admitted);
}
