//! # ABI Boundary Note
//!
//! Host-side Rust fail-closed integration test exercising `FileOperationLedger`,
//! `AdmissionReceipt`, `LedgerEntry`, and `OperationId` strictly above the Roc
//! host ABI defined in `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`. No C/Wasm FFI symbols or Roc
//! platform bindings are declared or crossed here.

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
fn file_ledger_corrupt_header_line_halts_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corrupt-header.ledger");
    std::fs::write(&path, "not-a-valid-header op=61\n").unwrap();

    let ledger = FileOperationLedger::new(&path);
    let op = OperationId::new("op-corrupt-1").unwrap();
    let _ = sample_entry(1, OpState::Admitted);
    let _ = ledger.entry(&op);
}
