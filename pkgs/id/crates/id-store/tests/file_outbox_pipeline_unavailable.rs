#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_core::admission_gate::{
    AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_store::admission::{
    AdmissionPipeline, FileOutboxJournal, LifecycleRejection, MemoryOperationLedger,
};

#[test]
fn pipeline_retry_outbox_surfaces_corrupt_journal_as_outbox_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corrupt-pipeline.outbox");
    std::fs::write(&path, "corrupt-outbox-line\n").unwrap();

    let gate = AdmissionGate::new(
        GatePolicy::admitting(["id/atlas".to_owned()]),
        Arc::new(StaticSignerDirectory::new()),
        Arc::new(ScopeBindingAuthorizer),
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(FileOutboxJournal::new(&path)),
    );

    let err = pipeline.retry_outbox().unwrap_err();
    assert_eq!(err.stage(), "outbox");
    assert_eq!(err.class(), "outbox_unavailable");
    assert!(matches!(err, LifecycleRejection::OutboxUnavailable { .. }));
}
