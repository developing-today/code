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
fn file_ledger_survives_drop_and_fresh_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("restart.ledger");
    let op = OperationId::new("op-restart-1").unwrap();
    let entry = sample_entry(3, OpState::Committed);
    {
        let writer = FileOperationLedger::new(&path);
        writer.record(op.clone(), entry.clone());
    }
    let reader = FileOperationLedger::new(&path);
    let loaded = reader.entry(&op).unwrap();
    assert_eq!(loaded.envelope_id, entry.envelope_id);
    assert_eq!(loaded.state, OpState::Committed);
}
