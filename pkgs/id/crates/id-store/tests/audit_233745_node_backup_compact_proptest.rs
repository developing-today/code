#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::node_backup::compact`
//! (`compact_redb_file` and `compact_node_redb_stores`).

use std::collections::BTreeSet;
use std::fs;

use id_store::node_backup::{compact_node_redb_stores, compact_redb_file};
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::TempDir;

const TEST_TABLE: TableDefinition<'_, u64, &[u8]> = TableDefinition::new("audit_entries");

fn create_populated_redb(path: &std::path::Path, key_count: u64, payload_len: usize) {
    let db = Database::create(path).unwrap();
    let payload = vec![0xABu8; payload_len];
    let write_txn = db.begin_write().unwrap();
    {
        let mut table = write_txn.open_table(TEST_TABLE).unwrap();
        for k in 0..key_count {
            table.insert(k, payload.as_slice()).unwrap();
        }
    }
    write_txn.commit().unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn compact_redb_file_preserves_accounting_invariant(
        key_count in 1u64..8,
        payload_len in 16usize..256,
    ) {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("store.redb");
        create_populated_redb(&db_path, key_count, payload_len);

        let report = compact_redb_file(&db_path).unwrap();
        prop_assert_eq!(report.path, db_path);
        prop_assert!(report.before_bytes > 0);
        prop_assert!(report.after_bytes > 0);
        prop_assert_eq!(
            report.bytes_reclaimed,
            report.before_bytes.saturating_sub(report.after_bytes)
        );
    }

    #[test]
    fn compact_node_redb_stores_aggregates_totals_and_sorts_paths(
        root_names in prop::collection::btree_set("[a-z]{3,8}", 1..4),
        iroh_names in prop::collection::btree_set("[a-z]{3,8}", 0..3),
    ) {
        let dir = TempDir::new().unwrap();
        let mut expected_count = 0usize;

        for name in &root_names {
            let p = dir.path().join(format!("{name}.redb"));
            create_populated_redb(&p, 2, 32);
            expected_count += 1;
        }
        // Non-.redb files must be ignored.
        fs::write(dir.path().join("notes.txt"), b"ignore me").unwrap();

        if !iroh_names.is_empty() {
            let iroh_dir = dir.path().join(".iroh-store");
            fs::create_dir_all(&iroh_dir).unwrap();
            for name in &iroh_names {
                let p = iroh_dir.join(format!("{name}.redb"));
                create_populated_redb(&p, 2, 32);
                expected_count += 1;
            }
            fs::write(iroh_dir.join("readme.md"), b"ignore me").unwrap();
        }

        let report = compact_node_redb_stores(dir.path()).unwrap();
        prop_assert_eq!(report.data_root, dir.path());
        prop_assert_eq!(report.stores.len(), expected_count);

        let sum_before: u64 = report.stores.iter().map(|s| s.before_bytes).sum();
        let sum_after: u64 = report.stores.iter().map(|s| s.after_bytes).sum();
        let sum_reclaimed: u64 = report.stores.iter().map(|s| s.bytes_reclaimed).sum();
        prop_assert_eq!(report.total_before_bytes, sum_before);
        prop_assert_eq!(report.total_after_bytes, sum_after);
        prop_assert_eq!(report.total_reclaimed_bytes, sum_reclaimed);

        let mut sorted_paths: Vec<_> = report.stores.iter().map(|s| s.path.clone()).collect();
        let actual_paths = sorted_paths.clone();
        sorted_paths.sort();
        prop_assert_eq!(actual_paths, sorted_paths);

        let unique: BTreeSet<_> = report.stores.iter().map(|s| s.path.clone()).collect();
        prop_assert_eq!(unique.len(), expected_count);
    }

    #[test]
    fn compact_redb_file_rejects_missing_file(
        stem in "[a-z0-9]{4,10}",
    ) {
        let dir = TempDir::new().unwrap();
        let missing = dir.path().join(format!("{stem}.redb"));
        prop_assert!(compact_redb_file(&missing).is_err());
    }

    #[test]
    fn compact_node_redb_stores_empty_dir_reports_zero_totals(
        noise_files in prop::collection::btree_set("[a-z]{3,8}", 0..4),
    ) {
        let dir = TempDir::new().unwrap();
        for name in noise_files {
            fs::write(dir.path().join(format!("{name}.log")), b"log").unwrap();
        }
        let report = compact_node_redb_stores(dir.path()).unwrap();
        prop_assert!(report.stores.is_empty());
        prop_assert_eq!(report.total_before_bytes, 0);
        prop_assert_eq!(report.total_after_bytes, 0);
        prop_assert_eq!(report.total_reclaimed_bytes, 0);
    }
}
