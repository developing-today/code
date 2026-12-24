//! Integration contract tests for `id_store::vfs_turso_store` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_projector::StoreError;
use id_store::vfs_turso_store::TursoStore;

#[derive(Debug)]
struct FailingTransport;

impl PipelineTransport for FailingTransport {
    fn pipeline(&self, _body: &[u8]) -> Result<Vec<u8>, TursoError> {
        Err(TursoError::Transport(String::from(
            "simulated offline endpoint",
        )))
    }
}

#[test]
fn open_propagates_transport_error() {
    let err = TursoStore::open(FailingTransport, "atlas", "tenant:b78").unwrap_err();
    assert_eq!(err, StoreError::Unavailable);
}
