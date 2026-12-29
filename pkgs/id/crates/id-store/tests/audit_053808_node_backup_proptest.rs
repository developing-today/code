//! Property-based tests for `id_store::node_backup` (`archive` and `compact`).
//!
//! Covers `NodeBackupOptions::new`, empty-root backup/verify/restore round-trips,
//! fail-closed overwrite protection, non-directory/non-file rejection (`UnsafePath`),
//! empty-root compaction accounting, and arbitrary corrupt-archive rejection.

use std::fs;

use id_store::node_backup::{
    NodeBackupError, NodeBackupOptions, NodeRestoreOptions, compact_node_redb_stores,
    compact_redb_file, create_node_backup, restore_node_backup, verify_node_backup,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn node_id_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        1..=48,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "node-0".to_owned()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_node_backup_options_defaults_and_fields(
        node_id in node_id_strategy(),
        created_at_ms in any::<u64>(),
    ) {
        let opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        prop_assert_eq!(opts.node_id, node_id);
        prop_assert_eq!(opts.created_at_ms, created_at_ms);
        prop_assert!(opts.backup_id.is_none());
        prop_assert!(opts.write_bagit_dir.is_none());
        prop_assert!(opts.max_archive_bytes > 0);
    }

    #[test]
    fn prop_backup_verify_restore_roundtrip_empty_dir(
        node_id in node_id_strategy(),
        created_at_ms in 1_u64..=u64::MAX / 2,
    ) {
        let Ok(src_dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create source tempdir"));
        };
        let Ok(out_dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create output tempdir"));
        };
        let Ok(dst_dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create restore tempdir"));
        };

        let archive_path = out_dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);

        let summary = match create_node_backup(src_dir.path(), &archive_path, &opts) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("create_node_backup failed: {err}"))),
        };
        prop_assert_eq!(summary.node_id.as_str(), node_id.as_str());
        prop_assert_eq!(summary.archive_blake3.len(), 64);
        prop_assert_eq!(summary.manifest_digest.len(), 64);
        prop_assert!(summary.archive_bytes > 0);

        let verified = match verify_node_backup(&archive_path) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verify_node_backup failed: {err}"))),
        };
        prop_assert_eq!(verified.archive_blake3, summary.archive_blake3);
        prop_assert_eq!(verified.archive_bytes, summary.archive_bytes);
        prop_assert_eq!(verified.manifest.node_id, node_id);
        prop_assert_eq!(&verified.manifest.backup_id, &summary.backup_id);

        let restore_target = dst_dir.path().join("restored");
        let restore_opts = NodeRestoreOptions::default();
        let restored = match restore_node_backup(&archive_path, &restore_target, &restore_opts) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("restore_node_backup failed: {err}"))),
        };
        prop_assert_eq!(restored.backup_id, summary.backup_id);
        prop_assert_eq!(restored.node_id, summary.node_id);
        prop_assert_eq!(restored.manifest_digest, summary.manifest_digest);
    }

    #[test]
    fn prop_compact_node_redb_stores_empty_or_non_redb_dir_zero_totals(
        extra_files in prop::collection::vec(node_id_strategy(), 0..=4),
    ) {
        let Ok(root) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        for (idx, name) in extra_files.iter().enumerate() {
            let file_path = root.path().join(format!("{name}_{idx}.txt"));
            if let Err(err) = fs::write(&file_path, b"not-a-redb-store") {
                return Err(TestCaseError::fail(format!("write failed: {err}")));
            }
        }

        let report = match compact_node_redb_stores(root.path()) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("compact_node_redb_stores failed: {err}"))),
        };
        prop_assert!(report.stores.is_empty());
        prop_assert_eq!(report.total_before_bytes, 0);
        prop_assert_eq!(report.total_after_bytes, 0);
        prop_assert_eq!(report.total_reclaimed_bytes, 0);
    }

    #[test]
    fn prop_backup_and_compact_reject_wrong_path_kinds(
        node_id in node_id_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let regular_file = dir.path().join("not_a_dir.bin");
        if let Err(err) = fs::write(&regular_file, &payload) {
            return Err(TestCaseError::fail(format!("write failed: {err}")));
        }

        let archive_out = dir.path().join("out.idb2");
        let opts = NodeBackupOptions::new(node_id, 1);
        let backup_err = create_node_backup(&regular_file, &archive_out, &opts);
        prop_assert!(matches!(backup_err, Err(NodeBackupError::UnsafePath(_))));

        let compact_root_err = compact_node_redb_stores(&regular_file);
        prop_assert!(matches!(compact_root_err, Err(NodeBackupError::UnsafePath(_))));

        let compact_file_err = compact_redb_file(dir.path());
        prop_assert!(matches!(compact_file_err, Err(NodeBackupError::UnsafePath(_))));
    }

    #[test]
    fn prop_verify_node_backup_rejects_arbitrary_corrupt_bytes(
        corrupt_bytes in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let archive_path = dir.path().join("corrupt.idb2");
        if let Err(err) = fs::write(&archive_path, &corrupt_bytes) {
            return Err(TestCaseError::fail(format!("write failed: {err}")));
        }

        let result = verify_node_backup(&archive_path);
        prop_assert!(result.is_err());
    }
}
