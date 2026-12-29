//! Property-based audit suite for [`id_store::node_backup::compact`] (#22035, #22021, #4405).
//!
//! Validates:
//! 1. `compact_redb_file` preserves all live table entries byte-for-byte after deletion + compaction
//!    and reports exact `before_bytes`, `after_bytes`, and `bytes_reclaimed`.
//! 2. `compact_node_redb_stores` discovers top-level and `.iroh-store/` `.redb` files
//!    (case-insensitive extension), skips decoys and deeper subdirectories, sorts deterministically,
//!    and aggregates saturating totals accurately.
//! 3. `compact_redb_file` fails closed with `NodeBackupError::Redb` on arbitrary corrupt/empty
//!    regular files.
//! 4. Both entrypoints reject directories, non-regular files, missing paths, and (on Unix)
//!    symlinks fail-closed while skipping symlinked entries inside a valid `data_root`.
//! 5. `RedbCompactionReport` and `NodeCompactionReport` survive serde JSON round-trips across
//!    boundary `u64` counts (`0`, `u64::MAX`) and arbitrary paths.
//! 6. Empty/decoy-only directories produce zero-store reports, and repeated compaction passes are
//!    idempotent with exact `second.before_bytes == first.after_bytes` continuity.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use proptest::prelude::*;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use id_store::node_backup::{
    NodeBackupError, NodeCompactionReport, RedbCompactionReport, compact_node_redb_stores,
    compact_redb_file,
};

const AUDIT_TABLE: TableDefinition<'static, u64, &'static [u8]> =
    TableDefinition::new("audit_compact_20261226_v1");

fn create_populated_redb(
    path: &Path,
    entries: &BTreeMap<u64, Vec<u8>>,
    deleted_keys: &[u64],
) -> Result<(), TestCaseError> {
    let db = Database::create(path)
        .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?;

    let write_txn = db
        .begin_write()
        .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
    {
        let mut table = write_txn
            .open_table(AUDIT_TABLE)
            .map_err(|err| TestCaseError::fail(format!("open_table failed: {err}")))?;
        for (&k, v) in entries {
            table
                .insert(k, v.as_slice())
                .map_err(|err| TestCaseError::fail(format!("table.insert failed: {err}")))?;
        }
    }
    write_txn
        .commit()
        .map_err(|err| TestCaseError::fail(format!("commit failed: {err}")))?;

    if !deleted_keys.is_empty() {
        let del_txn = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("del begin_write failed: {err}")))?;
        {
            let mut table = del_txn
                .open_table(AUDIT_TABLE)
                .map_err(|err| TestCaseError::fail(format!("del open_table failed: {err}")))?;
            for &k in deleted_keys {
                let _ = table
                    .remove(k)
                    .map_err(|err| TestCaseError::fail(format!("table.remove failed: {err}")))?;
            }
        }
        del_txn
            .commit()
            .map_err(|err| TestCaseError::fail(format!("del commit failed: {err}")))?;
    }

    Ok(())
}

fn read_all_entries(path: &Path) -> Result<BTreeMap<u64, Vec<u8>>, TestCaseError> {
    let db = Database::open(path)
        .map_err(|err| TestCaseError::fail(format!("Database::open failed: {err}")))?;
    let read_txn = db
        .begin_read()
        .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
    let table = read_txn
        .open_table(AUDIT_TABLE)
        .map_err(|err| TestCaseError::fail(format!("open_table read failed: {err}")))?;
    let mut out = BTreeMap::new();
    let iter = table
        .iter()
        .map_err(|err| TestCaseError::fail(format!("table.iter failed: {err}")))?;
    for item in iter {
        let (k, v) =
            item.map_err(|err| TestCaseError::fail(format!("table iter item failed: {err}")))?;
        out.insert(k.value(), v.value().to_vec());
    }
    Ok(out)
}

fn arb_u64_boundary() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(4096_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn arb_redb_report() -> impl Strategy<Value = RedbCompactionReport> {
    (
        "[a-z0-9_-]{1,12}",
        arb_u64_boundary(),
        arb_u64_boundary(),
        any::<bool>(),
    )
        .prop_map(|(stem, before_bytes, after_bytes, compacted)| {
            let bytes_reclaimed = before_bytes.saturating_sub(after_bytes);
            RedbCompactionReport {
                path: PathBuf::from(format!("/var/lib/id/{stem}.redb")),
                before_bytes,
                after_bytes,
                bytes_reclaimed,
                compacted,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn prop_compact_redb_file_preserves_live_entries_and_byte_accounting(
        pairs in prop::collection::btree_map(0u64..=64u64, prop::collection::vec(any::<u8>(), 0..=512), 1..=16),
        delete_mask in prop::collection::vec(0u64..=64u64, 0..=12),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let db_path = dir.path().join("store.redb");

        create_populated_redb(&db_path, &pairs, &delete_mask)?;
        let before_disk = fs::metadata(&db_path)
            .map_err(|err| TestCaseError::fail(format!("metadata before failed: {err}")))?
            .len();

        let report = compact_redb_file(&db_path)
            .map_err(|err| TestCaseError::fail(format!("compact_redb_file failed: {err}")))?;
        let after_disk = fs::metadata(&db_path)
            .map_err(|err| TestCaseError::fail(format!("metadata after failed: {err}")))?
            .len();

        prop_assert_eq!(report.path.as_path(), db_path.as_path());
        prop_assert_eq!(report.before_bytes, before_disk);
        prop_assert_eq!(report.after_bytes, after_disk);
        prop_assert_eq!(report.bytes_reclaimed, before_disk.saturating_sub(after_disk));

        let mut expected = pairs;
        for k in &delete_mask {
            expected.remove(k);
        }
        let actual = read_all_entries(&db_path)?;
        prop_assert_eq!(actual, expected);

        let encoded = serde_json::to_string(&report)
            .map_err(|err| TestCaseError::fail(format!("serde encode failed: {err}")))?;
        let decoded: RedbCompactionReport = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("serde decode failed: {err}")))?;
        prop_assert_eq!(decoded, report);
    }

    #[test]
    fn prop_compact_node_redb_stores_discovery_sorting_and_aggregation(
        top_names in prop::collection::btree_set("[a-z0-9]{1,8}", 0..=3),
        iroh_names in prop::collection::btree_set("[a-z0-9]{1,8}", 0..=2),
        use_upper_ext in any::<bool>(),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let root = dir.path();

        let mut expected_paths = Vec::new();
        let ext = if use_upper_ext { "REDB" } else { "redb" };

        let mut sample = BTreeMap::new();
        sample.insert(1_u64, vec![0x5a_u8; 64]);

        for name in &top_names {
            let p = root.join(format!("{name}.{ext}"));
            create_populated_redb(&p, &sample, &[])?;
            expected_paths.push(p);
        }

        if !iroh_names.is_empty() {
            let iroh_dir = root.join(".iroh-store");
            fs::create_dir(&iroh_dir)
                .map_err(|err| TestCaseError::fail(format!("create .iroh-store failed: {err}")))?;
            for name in &iroh_names {
                let p = iroh_dir.join(format!("{name}.redb"));
                create_populated_redb(&p, &sample, &[])?;
                expected_paths.push(p);
            }
        }

        // Decoys and nested directories must be ignored.
        fs::write(root.join("ignore.txt"), b"not redb")
            .map_err(|err| TestCaseError::fail(format!("write decoy txt failed: {err}")))?;
        fs::write(root.join("ignore.redb.bak"), b"not redb")
            .map_err(|err| TestCaseError::fail(format!("write decoy bak failed: {err}")))?;
        let nested = root.join("nested");
        fs::create_dir(&nested)
            .map_err(|err| TestCaseError::fail(format!("create nested dir failed: {err}")))?;
        fs::write(nested.join("unscanned.redb"), b"corrupt-if-scanned")
            .map_err(|err| TestCaseError::fail(format!("write nested decoy failed: {err}")))?;

        expected_paths.sort();

        let report = compact_node_redb_stores(root)
            .map_err(|err| TestCaseError::fail(format!("compact_node_redb_stores failed: {err}")))?;

        prop_assert_eq!(report.data_root.as_path(), root);
        let actual_paths: Vec<PathBuf> = report.stores.iter().map(|s| s.path.clone()).collect();
        prop_assert_eq!(&actual_paths, &expected_paths);
        for w in report.stores.windows(2) {
            prop_assert!(w[0].path < w[1].path);
        }

        let sum_before = report
            .stores
            .iter()
            .fold(0_u64, |acc, s| acc.saturating_add(s.before_bytes));
        let sum_after = report
            .stores
            .iter()
            .fold(0_u64, |acc, s| acc.saturating_add(s.after_bytes));
        let sum_reclaimed = report
            .stores
            .iter()
            .fold(0_u64, |acc, s| acc.saturating_add(s.bytes_reclaimed));
        prop_assert_eq!(report.total_before_bytes, sum_before);
        prop_assert_eq!(report.total_after_bytes, sum_after);
        prop_assert_eq!(report.total_reclaimed_bytes, sum_reclaimed);

        let encoded = serde_json::to_string(&report)
            .map_err(|err| TestCaseError::fail(format!("node report encode failed: {err}")))?;
        let decoded: NodeCompactionReport = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("node report decode failed: {err}")))?;
        prop_assert_eq!(decoded, report);
    }

    #[test]
    fn prop_compact_redb_file_rejects_corrupt_or_empty_files(
        junk in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let bad_path = dir.path().join("corrupt.redb");
        fs::write(&bad_path, &junk)
            .map_err(|err| TestCaseError::fail(format!("write corrupt failed: {err}")))?;

        let result = compact_redb_file(&bad_path);
        match result {
            Err(NodeBackupError::Redb { path, detail }) => {
                prop_assert_eq!(path, bad_path);
                prop_assert!(!detail.is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected NodeBackupError::Redb for corrupt file, got: {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_compact_entrypoints_reject_non_regular_missing_and_symlinks(
        stem in "[a-z0-9]{1,8}",
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let root = dir.path();

        // Directory passed to compact_redb_file -> UnsafePath
        prop_assert!(matches!(
            compact_redb_file(root),
            Err(NodeBackupError::UnsafePath(_))
        ));

        // Missing file passed to compact_redb_file / compact_node_redb_stores -> Io
        let missing = root.join(format!("{stem}-missing.redb"));
        prop_assert!(matches!(
            compact_redb_file(&missing),
            Err(NodeBackupError::Io(_))
        ));
        prop_assert!(matches!(
            compact_node_redb_stores(&missing),
            Err(NodeBackupError::Io(_))
        ));

        // Regular file passed to compact_node_redb_stores -> UnsafePath
        let reg_file = root.join(format!("{stem}.txt"));
        fs::write(&reg_file, b"hello")
            .map_err(|err| TestCaseError::fail(format!("write reg_file failed: {err}")))?;
        prop_assert!(matches!(
            compact_node_redb_stores(&reg_file),
            Err(NodeBackupError::UnsafePath(_))
        ));

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let sym_file = root.join(format!("{stem}-link.redb"));
            symlink(&reg_file, &sym_file)
                .map_err(|err| TestCaseError::fail(format!("symlink file failed: {err}")))?;
            prop_assert!(matches!(
                compact_redb_file(&sym_file),
                Err(NodeBackupError::UnsafePath(_))
            ));

            let sym_dir = root.join(format!("{stem}-dir-link"));
            symlink(root, &sym_dir)
                .map_err(|err| TestCaseError::fail(format!("symlink dir failed: {err}")))?;
            prop_assert!(matches!(
                compact_node_redb_stores(&sym_dir),
                Err(NodeBackupError::UnsafePath(_))
            ));

            // Symlinked .redb inside valid root is silently skipped fail-closed.
            let report = compact_node_redb_stores(root)
                .map_err(|err| TestCaseError::fail(format!("compact with symlink child failed: {err}")))?;
            prop_assert!(report.stores.is_empty());
        }
    }

    #[test]
    fn prop_compact_node_redb_stores_empty_and_idempotent_second_pass(
        store_count in 0usize..=2usize,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let root = dir.path();

        let mut sample = BTreeMap::new();
        sample.insert(7_u64, vec![0x33_u8; 128]);
        for idx in 0..store_count {
            let p = root.join(format!("s{idx}.redb"));
            create_populated_redb(&p, &sample, &[])?;
        }

        let first = compact_node_redb_stores(root)
            .map_err(|err| TestCaseError::fail(format!("first pass failed: {err}")))?;
        let second = compact_node_redb_stores(root)
            .map_err(|err| TestCaseError::fail(format!("second pass failed: {err}")))?;

        prop_assert_eq!(first.stores.len(), store_count);
        prop_assert_eq!(second.stores.len(), store_count);
        if store_count == 0 {
            prop_assert_eq!(first.total_before_bytes, 0);
            prop_assert_eq!(first.total_after_bytes, 0);
            prop_assert_eq!(first.total_reclaimed_bytes, 0);
        }
        for (a, b) in first.stores.iter().zip(second.stores.iter()) {
            prop_assert_eq!(&a.path, &b.path);
            prop_assert_eq!(b.before_bytes, a.after_bytes);
        }
    }
}

proptest! {
    #[test]
    fn prop_report_serde_json_roundtrip_arbitrary_counts(
        stores in prop::collection::vec(arb_redb_report(), 0..=8),
        root_name in "[a-z0-9_-]{1,12}",
    ) {
        let total_before_bytes = stores
            .iter()
            .fold(0_u64, |acc, s| acc.saturating_add(s.before_bytes));
        let total_after_bytes = stores
            .iter()
            .fold(0_u64, |acc, s| acc.saturating_add(s.after_bytes));
        let total_reclaimed_bytes = stores
            .iter()
            .fold(0_u64, |acc, s| acc.saturating_add(s.bytes_reclaimed));

        let report = NodeCompactionReport {
            data_root: PathBuf::from(format!("/srv/{root_name}")),
            stores,
            total_before_bytes,
            total_after_bytes,
            total_reclaimed_bytes,
        };

        let json = serde_json::to_string(&report)
            .map_err(|err| TestCaseError::fail(format!("to_string failed: {err}")))?;
        let roundtrip: NodeCompactionReport = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("from_str failed: {err}")))?;
        prop_assert_eq!(roundtrip, report);
    }
}
