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
fn file_ledger_resets_cached_fold_after_file_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deleted.ledger");
    let ledger = FileOperationLedger::new(&path);
    let op = OperationId::new("op-del-1").unwrap();

    ledger.record(op.clone(), sample_entry(8, OpState::Committed));
    assert!(ledger.entry(&op).is_some());

    std::fs::remove_file(&path).unwrap();
    assert!(
        ledger.entry(&op).is_none(),
        "missing file must reset fold to empty rather than returning cached entry"
    );
}
