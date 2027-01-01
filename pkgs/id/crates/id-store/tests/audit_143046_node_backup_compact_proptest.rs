//! Property-based audit suite for `id_store::node_backup::compact`
//! (`pkgs/id/crates/id-store/src/node_backup/compact.rs`).
//!
//! Refs #22035.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T14:30:46Z,
//! local=2026-12-29T08:30:46-06:00.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use id_store::node_backup::{
    NodeBackupError, NodeCompactionReport, RedbCompactionReport, compact_node_redb_stores,
    compact_redb_file,
};
use proptest::prelude::*;
use redb::{Database, ReadableDatabase as _, ReadableTable as _, TableDefinition};
use tempfile::tempdir;

const KV: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("compact_audit_kv_v1");

fn create_populated_redb(
    path: &std::path::Path,
    entries: &BTreeMap<String, Vec<u8>>,
) -> Result<(), TestCaseError> {
    let db = Database::create(path).map_err(|e| TestCaseError::fail(e.to_string()))?;
    let tx = db
        .begin_write()
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    {
        let mut tbl = tx
            .open_table(KV)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        for (k, v) in entries {
            tbl.insert(k.as_str(), v.as_slice())
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }
    }
    tx.commit()
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    Ok(())
}

fn read_all_kv(path: &std::path::Path) -> Result<BTreeMap<String, Vec<u8>>, TestCaseError> {
    let db = Database::open(path).map_err(|e| TestCaseError::fail(e.to_string()))?;
    let tx = db
        .begin_read()
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    let tbl = tx
        .open_table(KV)
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    let mut out = BTreeMap::new();
    for item in tbl.iter().map_err(|e| TestCaseError::fail(e.to_string()))? {
        let (k, v) = item.map_err(|e| TestCaseError::fail(e.to_string()))?;
        out.insert(k.value().to_owned(), v.value().to_vec());
    }
    Ok(out)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn prop_compact_redb_file_preserves_data_and_byte_accounting(
        entries in prop::collection::btree_map("[a-z0-9]{1,12}", prop::collection::vec(any::<u8>(), 0..=128), 1..=16),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let db_path = dir.path().join("single.redb");
        create_populated_redb(&db_path, &entries)?;

        let report = compact_redb_file(&db_path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&report.path, &db_path);
        prop_assert!(report.before_bytes > 0);
        prop_assert!(report.after_bytes > 0);
        prop_assert_eq!(
            report.bytes_reclaimed,
            report.before_bytes.saturating_sub(report.after_bytes)
        );

        let json = serde_json::to_string(&report)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: RedbCompactionReport = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, report);

        let after = read_all_kv(&db_path)?;
        prop_assert_eq!(after, entries);
    }

    #[test]
    fn prop_compact_redb_file_rejects_directory_as_unsafe_path(
        sub in "[a-z0-9]{1,10}",
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let sub_dir = dir.path().join(format!("{sub}.redb"));
        fs::create_dir(&sub_dir).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let res = compact_redb_file(&sub_dir);
        prop_assert!(matches!(res, Err(NodeBackupError::UnsafePath(_))));
    }

    #[test]
    fn prop_compact_node_redb_stores_discovers_sorted_stores_and_sums_exact_totals(
        top_count in 1usize..=3,
        iroh_count in 0usize..=2,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut expected_paths = Vec::new();
        let sample = BTreeMap::from([("k".to_owned(), vec![1u8, 2, 3, 4])]);

        for idx in 0..top_count {
            let ext = if idx % 2 == 0 { "redb" } else { "REDB" };
            let p = dir.path().join(format!("store_{idx}.{ext}"));
            create_populated_redb(&p, &sample)?;
            expected_paths.push(p);
        }
        // Non-redb file must be ignored.
        fs::write(dir.path().join("notes.txt"), b"ignore")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        if iroh_count > 0 {
            let iroh = dir.path().join(".iroh-store");
            fs::create_dir(&iroh).map_err(|e| TestCaseError::fail(e.to_string()))?;
            for idx in 0..iroh_count {
                let p = iroh.join(format!("iroh_{idx}.redb"));
                create_populated_redb(&p, &sample)?;
                expected_paths.push(p);
            }
        }
        expected_paths.sort();

        let report = compact_node_redb_stores(dir.path())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let actual_paths: Vec<PathBuf> = report.stores.iter().map(|s| s.path.clone()).collect();
        prop_assert_eq!(actual_paths, expected_paths);

        let sum_before: u64 = report.stores.iter().map(|s| s.before_bytes).sum();
        let sum_after: u64 = report.stores.iter().map(|s| s.after_bytes).sum();
        let sum_reclaimed: u64 = report.stores.iter().map(|s| s.bytes_reclaimed).sum();
        prop_assert_eq!(report.total_before_bytes, sum_before);
        prop_assert_eq!(report.total_after_bytes, sum_after);
        prop_assert_eq!(report.total_reclaimed_bytes, sum_reclaimed);
    }

    #[test]
    fn prop_compact_node_redb_stores_rejects_regular_file_as_data_root(
        name in "[a-z0-9]{1,10}",
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let file = dir.path().join(format!("{name}.dat"));
        fs::write(&file, b"not a directory").map_err(|e| TestCaseError::fail(e.to_string()))?;
        let res = compact_node_redb_stores(&file);
        prop_assert!(matches!(res, Err(NodeBackupError::UnsafePath(_))));
    }

    #[test]
    fn prop_node_compaction_report_serde_roundtrip(
        before in 0u64..10_000_000u64,
        after in 0u64..10_000_000u64,
        compacted in any::<bool>(),
    ) {
        let reclaimed = before.saturating_sub(after);
        let item = RedbCompactionReport {
            path: PathBuf::from("/tmp/node/test.redb"),
            before_bytes: before,
            after_bytes: after,
            bytes_reclaimed: reclaimed,
            compacted,
        };
        let report = NodeCompactionReport {
            data_root: PathBuf::from("/tmp/node"),
            stores: vec![item],
            total_before_bytes: before,
            total_after_bytes: after,
            total_reclaimed_bytes: reclaimed,
        };
        let encoded = serde_json::to_string(&report)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: NodeCompactionReport = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, report);
    }
}
