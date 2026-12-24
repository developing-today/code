//! Integration contract tests for `id_store::vfs_snapshot` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::vfs_manifest::EpochKey;
use id_store::vfs_snapshot::{OrphanClass, orphan_scan, read_snapshot, snapshot_digest};

#[test]
fn snapshot_digest_and_orphan_class_contract() {
    let d1 = snapshot_digest(b"parquet-bytes-b78");
    let d2 = snapshot_digest(b"parquet-bytes-b78");
    let d3 = snapshot_digest(b"other-bytes");
    assert_eq!(d1, d2);
    assert_ne!(d1, d3);
    assert!(!d1.is_empty());

    assert_eq!(OrphanClass::AllDeleted.token(), "all-deleted");
    assert_eq!(OrphanClass::NoFresh.token(), "no-fresh");

    // Empty row slice yields no orphan candidates.
    assert!(orphan_scan(&[], "atlas", "tenant:b78", &EpochKey::snapshot(1)).is_empty());

    // Non-Parquet bytes must fail cleanly in read_snapshot.
    assert!(read_snapshot(b"not-a-parquet-file").is_err());
}
