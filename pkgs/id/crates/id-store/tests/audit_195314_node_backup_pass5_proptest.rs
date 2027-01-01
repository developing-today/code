//! Pass 5 Batch 18 property-based audit tests for `id_store::node_backup`.
//!
//! Covers `NodeBackupOptions` / `NodeRestoreOptions`, end-to-end streaming
//! `create_node_backup` -> `verify_node_backup` -> `verify_node_backup_with_bagit`
//! -> `restore_node_backup` round-trips, fail-closed tamper / size-ceiling /
//! non-empty target protection, `compact_redb_file` / `compact_node_redb_stores`
//! byte accounting, and report JSON round-trips.
//!
//! Refs #22035, Refs #30278.

use std::fs;
use std::path::Path;

use id_store::node_backup::{
    NodeBackupError, NodeBackupOptions, NodeBackupSummary, NodeCompactionReport,
    NodeRestoreOptions, NodeRestoreSummary, RedbCompactionReport, compact_node_redb_stores,
    compact_redb_file, create_node_backup, restore_node_backup, verify_node_backup,
    verify_node_backup_with_bagit,
};
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::TempDir;

const AUDIT_TABLE: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("audit_kv");

fn create_sample_redb(path: &Path, entries: &[(String, Vec<u8>)]) -> Result<(), TestCaseError> {
    let db = Database::create(path).map_err(|e| TestCaseError::fail(e.to_string()))?;
    let write_txn = db
        .begin_write()
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    {
        let mut table = write_txn
            .open_table(AUDIT_TABLE)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        for (k, v) in entries {
            table
                .insert(k.as_str(), v.as_slice())
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }
    }
    write_txn
        .commit()
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn backup_verify_bagit_and_restore_roundtrip(
        node_id in "[a-z][a-z0-9_-]{2,20}",
        created_at_ms in 1u64..=10_000_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let tmp = TempDir::new().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let data_root = tmp.path().join("node-data");
        fs::create_dir_all(&data_root).map_err(|e| TestCaseError::fail(e.to_string()))?;

        let db_path = data_root.join("audit.redb");
        create_sample_redb(&db_path, &[("k1".to_owned(), payload)])?;

        let archive_path = tmp.path().join("out/node.idb2");
        let bagit_dir = tmp.path().join("bagit");
        let mut opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        opts.write_bagit_dir = Some(bagit_dir.clone());

        let summary = create_node_backup(&data_root, &archive_path, &opts)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&summary.node_id, &node_id);
        prop_assert_eq!(summary.archive_blake3.len(), 64);
        prop_assert_eq!(summary.manifest_digest.len(), 64);
        prop_assert!(summary.entry_count >= 2);
        prop_assert!(summary.bagit_report.is_some());

        // Summary JSON round-trip.
        let s_json = serde_json::to_string(&summary)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let s_back: NodeBackupSummary = serde_json::from_str(&s_json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(s_back, summary.clone());

        // Verify archive and BagIt companion.
        let verified = verify_node_backup(&archive_path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&verified.archive_blake3, &summary.archive_blake3);
        prop_assert_eq!(verified.archive_bytes, summary.archive_bytes);

        let verified_bagit = verify_node_backup_with_bagit(&archive_path, &bagit_dir)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(verified_bagit.bagit_report.is_some());

        // Restore into a fresh target root.
        let restore_root = tmp.path().join("restored");
        let restore_summary =
            restore_node_backup(&archive_path, &restore_root, &NodeRestoreOptions::default())
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&restore_summary.node_id, &node_id);
        prop_assert_eq!(&restore_summary.backup_id, &summary.backup_id);
        prop_assert!(restore_summary.stores_verified >= 1);

        // Restore summary JSON round-trip.
        let r_json = serde_json::to_string(&restore_summary)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let r_back: NodeRestoreSummary = serde_json::from_str(&r_json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(r_back, restore_summary);

        // Non-empty target_root with allow_overwrite == false must fail closed.
        let sentinel = restore_root.join("sentinel.txt");
        fs::write(&sentinel, b"keep-me").map_err(|e| TestCaseError::fail(e.to_string()))?;
        let err = restore_node_backup(&archive_path, &restore_root, &NodeRestoreOptions::default());
        prop_assert!(matches!(err, Err(NodeBackupError::TargetNotEmpty(_))));
        let sentinel_bytes = fs::read(&sentinel).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(sentinel_bytes, b"keep-me");
    }

    #[test]
    fn fail_closed_on_tamper_and_archive_size_ceiling(
        flip_offset in 0usize..=128usize,
    ) {
        let tmp = TempDir::new().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let data_root = tmp.path().join("src");
        fs::create_dir_all(&data_root).map_err(|e| TestCaseError::fail(e.to_string()))?;
        create_sample_redb(&data_root.join("store.redb"), &[("a".to_owned(), vec![42u8; 32])])?;

        let archive_path = tmp.path().join("backup.idb2");
        let opts = NodeBackupOptions::new("node-tamper", 1_700_000_000_000);
        let summary = create_node_backup(&data_root, &archive_path, &opts)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Ceiling below actual archive_bytes must fail with ArchiveTooLarge.
        let small_limit = summary.archive_bytes.saturating_sub(1);
        let restore_opts = NodeRestoreOptions {
            allow_overwrite: false,
            no_auto_pin: false,
            restore_mono_ms: 1,
            max_archive_bytes: small_limit,
        };
        let target_a = tmp.path().join("target-a");
        let res = restore_node_backup(&archive_path, &target_a, &restore_opts);
        let is_archive_too_large = matches!(
            res,
            Err(NodeBackupError::ArchiveTooLarge { actual, limit })
                if actual == summary.archive_bytes && limit == small_limit
        );
        prop_assert!(is_archive_too_large);
        prop_assert!(!target_a.exists());

        // Single-byte tamper must fail verify_node_backup and leave target_b untouched.
        let mut raw = fs::read(&archive_path).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(!raw.is_empty());
        let idx = flip_offset % raw.len();
        raw[idx] ^= 0xFF;
        let tampered_path = tmp.path().join("tampered.idb2");
        fs::write(&tampered_path, &raw).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(verify_node_backup(&tampered_path).is_err());

        let target_b = tmp.path().join("target-b");
        fs::create_dir_all(&target_b).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let keep = target_b.join("untouched.txt");
        fs::write(&keep, b"intact").map_err(|e| TestCaseError::fail(e.to_string()))?;
        let overwrite_opts = NodeRestoreOptions {
            allow_overwrite: true,
            ..NodeRestoreOptions::default()
        };
        prop_assert!(restore_node_backup(&tampered_path, &target_b, &overwrite_opts).is_err());
        let keep_after = fs::read(&keep).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(keep_after, b"intact");
    }

    #[test]
    fn compact_redb_accounting_and_unsafe_path_rejection(
        count in 1usize..=4usize,
    ) {
        let tmp = TempDir::new().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let data_root = tmp.path().join("compact-root");
        fs::create_dir_all(&data_root).map_err(|e| TestCaseError::fail(e.to_string()))?;

        for i in 0..count {
            let p = data_root.join(format!("s{i}.redb"));
            create_sample_redb(&p, &[("k".to_owned(), vec![u8::try_from(i).unwrap_or(0); 64])])?;
        }

        // Single-file compaction rejects a directory fail-closed.
        let dir_err = compact_redb_file(&data_root);
        prop_assert!(matches!(dir_err, Err(NodeBackupError::UnsafePath(_))));

        // Whole-node compaction rejects a regular file as data_root fail-closed.
        let first_db = data_root.join("s0.redb");
        let file_err = compact_node_redb_stores(&first_db);
        prop_assert!(matches!(file_err, Err(NodeBackupError::UnsafePath(_))));

        let single = compact_redb_file(&first_db)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(
            single.bytes_reclaimed,
            single.before_bytes.saturating_sub(single.after_bytes)
        );
        let single_json = serde_json::to_string(&single)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let single_back: RedbCompactionReport = serde_json::from_str(&single_json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(single_back, single);

        let report = compact_node_redb_stores(&data_root)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(report.stores.len(), count);
        let sum_before: u64 = report.stores.iter().map(|s| s.before_bytes).sum();
        let sum_after: u64 = report.stores.iter().map(|s| s.after_bytes).sum();
        let sum_reclaimed: u64 = report.stores.iter().map(|s| s.bytes_reclaimed).sum();
        prop_assert_eq!(report.total_before_bytes, sum_before);
        prop_assert_eq!(report.total_after_bytes, sum_after);
        prop_assert_eq!(report.total_reclaimed_bytes, sum_reclaimed);
        for pair in report.stores.windows(2) {
            prop_assert!(pair[0].path <= pair[1].path);
        }

        let report_json = serde_json::to_string(&report)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let report_back: NodeCompactionReport = serde_json::from_str(&report_json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(report_back, report);
    }
}
