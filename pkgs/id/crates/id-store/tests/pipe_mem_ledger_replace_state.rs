#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::admission_gate::AdmissionReceipt;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, PayloadId};
use id_store::admission::{
    LedgerEntry, MemoryOperationLedger, OpState, OperationId, OperationLedger,
};

#[test]
fn memory_operation_ledger_replaces_existing_entry() {
    let ledger = MemoryOperationLedger::new();
    let op = OperationId::new("op-mem-1").unwrap();
    let env_id = EnvelopeId::from_content_id(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"env").unwrap(),
    );
    let pay_id = PayloadId::of(HashProfile::RawBlake3_256, b"pay").unwrap();
    let receipt = AdmissionReceipt::from_recorded(
        env_id,
        pay_id,
        "alice".to_owned(),
        "tenant-a".to_owned(),
        3,
    );

    let mut entry = LedgerEntry {
        envelope_id: env_id,
        receipt,
        annotations: Vec::new(),
        prepare_cursor: 0,
        follow_ups: Vec::new(),
        state: OpState::Admitted,
    };
    ledger.record(op.clone(), entry.clone());
    assert_eq!(ledger.entry(&op).unwrap().state, OpState::Admitted);

    entry.state = OpState::Committed;
    entry.prepare_cursor = 1;
    ledger.record(op.clone(), entry);
    let loaded = ledger.entry(&op).unwrap();
    assert_eq!(loaded.state, OpState::Committed);
    assert_eq!(loaded.prepare_cursor, 1);
}
