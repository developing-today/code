#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::node_backup::archive`
//! (`create_node_backup`, `verify_node_backup`, `restore_node_backup`).

use std::fs;

use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, create_node_backup, restore_node_backup,
    verify_node_backup,
};
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::TempDir;

const AUDIT_TABLE: TableDefinition<'_, u64, &[u8]> = TableDefinition::new("audit_backup");

fn create_sample_store(path: &std::path::Path, entries: u64, payload: &[u8]) {
    let db = Database::create(path).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut table = tx.open_table(AUDIT_TABLE).unwrap();
        for k in 0..entries {
            table.insert(k, payload).unwrap();
        }
    }
    tx.commit().unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    #[test]
    fn backup_verify_and_restore_round_trip_preserves_stores(
        node_id in "[a-z0-9-]{3,12}",
        created_at_ms in 1u64..1_000_000_000u64,
        entry_count in 1u64..5,
        payload in prop::collection::vec(any::<u8>(), 8..64),
    ) {
        let src_dir = TempDir::new().unwrap();
        let out_dir = TempDir::new().unwrap();
        let restore_parent = TempDir::new().unwrap();

        let store_path = src_dir.path().join("events.redb");
        create_sample_store(&store_path, entry_count, &payload);

        let archive_path = out_dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        let summary = create_node_backup(src_dir.path(), &archive_path, &opts).unwrap();

        prop_assert_eq!(&summary.node_id, &node_id);
        prop_assert_eq!(summary.archive_blake3.len(), 64);
        prop_assert_eq!(summary.manifest_digest.len(), 64);
        prop_assert!(summary.archive_bytes > 0);
        prop_assert!(summary.stores.iter().any(|s| s == "events.redb"));

        let verified = verify_node_backup(&archive_path).unwrap();
        prop_assert_eq!(verified.archive_blake3, summary.archive_blake3);
        prop_assert_eq!(verified.archive_bytes, summary.archive_bytes);
        prop_assert_eq!(verified.manifest.node_id, node_id);
        prop_assert_eq!(verified.manifest.manifest_digest, summary.manifest_digest.clone());

        let target_root = restore_parent.path().join("restored");
        let restored = restore_node_backup(
            &archive_path,
            &target_root,
            &NodeRestoreOptions::default(),
        )
        .unwrap();
        prop_assert_eq!(restored.backup_id, summary.backup_id);
        prop_assert_eq!(restored.manifest_digest, summary.manifest_digest);
        prop_assert!(restored.stores_verified >= 1);
        prop_assert!(target_root.join("events.redb").is_file());
    }

    #[test]
    fn restore_refuses_non_empty_target_without_allow_overwrite(
        node_id in "[a-z]{3,8}",
        marker in "[a-z0-9]{4,12}",
    ) {
        let src_dir = TempDir::new().unwrap();
        let out_dir = TempDir::new().unwrap();
        let target_dir = TempDir::new().unwrap();

        create_sample_store(&src_dir.path().join("state.redb"), 1, b"abc");
        let archive_path = out_dir.path().join("backup.idb2");
        let opts = NodeBackupOptions::new(node_id, 42);
        create_node_backup(src_dir.path(), &archive_path, &opts).unwrap();

        let existing = target_dir.path().join("keep.txt");
        fs::write(&existing, marker.as_bytes()).unwrap();

        let res = restore_node_backup(
            &archive_path,
            target_dir.path(),
            &NodeRestoreOptions::default(),
        );
        prop_assert!(res.is_err());
        prop_assert_eq!(fs::read_to_string(&existing).unwrap(), marker);
    }

    #[test]
    fn verify_rejects_single_byte_tamper(
        node_id in "[a-z]{3,8}",
        flip_mask in 1u8..=255u8,
    ) {
        let src_dir = TempDir::new().unwrap();
        let out_dir = TempDir::new().unwrap();

        create_sample_store(&src_dir.path().join("tamper.redb"), 1, b"payload");
        let archive_path = out_dir.path().join("tamper.idb2");
        create_node_backup(src_dir.path(), &archive_path, &NodeBackupOptions::new(node_id, 99))
            .unwrap();

        let mut bytes = fs::read(&archive_path).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= flip_mask;
        fs::write(&archive_path, &bytes).unwrap();

        prop_assert!(verify_node_backup(&archive_path).is_err());
    }
}
