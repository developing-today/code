#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::admission::{MemoryOperationLedger, OperationId, OperationLedger};

#[test]
fn memory_operation_ledger_returns_none_when_empty() {
    let ledger = MemoryOperationLedger::new();
    let op = OperationId::new("op-empty-1").unwrap();
    assert!(ledger.entry(&op).is_none());
}
