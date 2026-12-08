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
fn file_ledger_rejected_state_persists_and_allows_retry_override() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rejected.ledger");
    let op = OperationId::new("op-rej-1").unwrap();
    let ledger = FileOperationLedger::new(&path);

    ledger.record(op.clone(), sample_entry(4, OpState::Rejected));
    let reopened = FileOperationLedger::new(&path);
    assert_eq!(reopened.entry(&op).unwrap().state, OpState::Rejected);

    reopened.record(op.clone(), sample_entry(5, OpState::Admitted));
    let third = FileOperationLedger::new(&path);
    let loaded = third.entry(&op).unwrap();
    assert_eq!(loaded.state, OpState::Admitted);
    assert_eq!(loaded.receipt.signer_id(), "signer-5");
}
