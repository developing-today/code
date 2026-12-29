//! Integration contract tests for `id_store::vfs_reconciler` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_projector::MemoryStore;
use id_store::vfs_reconciler::{
    AuditOutcome, DEFAULT_SEAL_THRESHOLD, RECONCILE_INTERVAL, ReconcileConfig, reconcile,
};

#[test]
fn default_config_and_empty_scope_reconcile() {
    assert_eq!(RECONCILE_INTERVAL.as_secs(), 300);
    assert_eq!(DEFAULT_SEAL_THRESHOLD, 1_000);

    let cfg = ReconcileConfig::default();
    assert_eq!(cfg.seal_threshold, DEFAULT_SEAL_THRESHOLD);

    let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut store = MemoryStore::new();
    let dispatch = ProfileDispatch::default();
    let key = SigningKey::from_bytes(&[7u8; 32]);

    let report = reconcile(
        &mut store,
        &mut bucket,
        "atlas",
        "tenant:b78",
        cfg,
        &dispatch,
        "signer-b78",
        &key,
    )
    .unwrap();
    assert_eq!(report.snapshots_folded, 0);
    assert_eq!(report.tombstones_folded, 0);
    assert_eq!(report.signals, 0);
    assert!(report.behind_cursor.is_empty());
    assert!(report.sealed.is_none());
    assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
}
