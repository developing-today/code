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
fn file_ledger_isolates_multiple_operation_ids_in_shared_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("multi.ledger");
    let ledger = FileOperationLedger::new(&path);

    let op_a = OperationId::new("op-alpha").unwrap();
    let op_b = OperationId::new("op-beta").unwrap();
    let op_c = OperationId::new("op-gamma").unwrap();

    ledger.record(op_a.clone(), sample_entry(1, OpState::Admitted));
    ledger.record(op_b.clone(), sample_entry(2, OpState::Committed));
    ledger.record(op_c.clone(), sample_entry(3, OpState::Rejected));
    ledger.record(op_a.clone(), sample_entry(1, OpState::Committed));

    let reopened = FileOperationLedger::new(&path);
    assert_eq!(reopened.entry(&op_a).unwrap().state, OpState::Committed);
    assert_eq!(reopened.entry(&op_b).unwrap().state, OpState::Committed);
    assert_eq!(reopened.entry(&op_c).unwrap().state, OpState::Rejected);
    assert_eq!(
        reopened.entry(&op_b).unwrap().receipt.signer_id(),
        "signer-2"
    );
}
