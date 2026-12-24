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
fn file_ledger_refolds_from_start_when_file_is_replaced_shorter() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shrink.ledger");
    let ledger = FileOperationLedger::new(&path);

    let op1 = OperationId::new("op-shrink-1").unwrap();
    let op2 = OperationId::new("op-shrink-2").unwrap();
    ledger.record(op1.clone(), sample_entry(1, OpState::Committed));
    ledger.record(op2.clone(), sample_entry(2, OpState::Committed));
    assert!(ledger.entry(&op2).is_some());

    // Keep only the first line (shorter than cached fold offset).
    let raw = std::fs::read_to_string(&path).unwrap();
    let first_line = raw.lines().next().unwrap();
    std::fs::write(&path, format!("{first_line}\n")).unwrap();

    assert!(ledger.entry(&op1).is_some());
    assert!(
        ledger.entry(&op2).is_none(),
        "truncated ledger must not serve stale cached entry"
    );
}
