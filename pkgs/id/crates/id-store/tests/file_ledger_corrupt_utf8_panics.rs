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
#[should_panic(expected = "durable admission ledger")]
fn file_ledger_invalid_utf8_halts_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corrupt-utf8.ledger");
    std::fs::write(&path, [0xff_u8, 0xfe, 0xfd, b'\n']).unwrap();

    let ledger = FileOperationLedger::new(&path);
    let op = OperationId::new("op-utf8-1").unwrap();
    let _ = sample_entry(1, OpState::Admitted);
    let _ = ledger.entry(&op);
}
