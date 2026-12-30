//! Property-based tests for `id_store::node_backup` (Pass 4 audit, run 164918).
//!
//! Refs #22035.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use id_store::node_backup::{
    NodeBackupError, NodeBackupOptions, NodeRestoreOptions, compact_node_redb_stores,
    create_node_backup, restore_node_backup, verify_node_backup,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_node_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

fn arb_filename() -> impl Strategy<Value = String> {
    // .json: only .redb/.json/.jsonl/.toml top-level files are collected
    // (src/node_backup/archive.rs:411-428); .txt would be silently skipped.
    "[a-z0-9_-]{1,16}\\.json"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_backup_verify_restore_roundtrip(
        node_id in arb_node_id(),
        created_at_ms in 1u64..1_000_000_000,
        files in prop::collection::btree_map(
            arb_filename(),
            prop::collection::vec(any::<u8>(), 0..256),
            1..5,
        ),
    ) {
        let dir = tempdir().unwrap();
        let data_root = dir.path().join("data");
        fs::create_dir_all(&data_root).unwrap();
        for (name, content) in &files {
            fs::write(data_root.join(name), content).unwrap();
        }

        let archive_path = dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        let summary = create_node_backup(&data_root, &archive_path, &opts).unwrap();
        prop_assert_eq!(&summary.node_id, &node_id);
        prop_assert!(summary.archive_bytes > 0);

        let verified = verify_node_backup(&archive_path).unwrap();
        prop_assert_eq!(&verified.archive_blake3, &summary.archive_blake3);
        prop_assert_eq!(&verified.manifest.node_id, &node_id);
        prop_assert_eq!(&verified.manifest.backup_id, &summary.backup_id);

        let restore_root = dir.path().join("restored");
        let restore_summary =
            restore_node_backup(&archive_path, &restore_root, &NodeRestoreOptions::default())
                .unwrap();
        prop_assert_eq!(&restore_summary.backup_id, &summary.backup_id);
        prop_assert_eq!(&restore_summary.manifest_digest, &summary.manifest_digest);
        prop_assert_eq!(restore_summary.restored_entries, files.len());

        for (name, expected) in &files {
            let actual = fs::read(restore_root.join(name)).unwrap();
            // expected: &Vec<u8> is non-Copy; compare by reference.
            prop_assert_eq!(&actual, expected);
        }
    }

    #[test]
    fn prop_restore_refuses_non_empty_target_without_overwrite(
        node_id in arb_node_id(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        sentinel in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempdir().unwrap();
        let data_root = dir.path().join("data");
        fs::create_dir_all(&data_root).unwrap();
        fs::write(data_root.join("payload.json"), &payload).unwrap();

        let archive_path = dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id, 42);
        create_node_backup(&data_root, &archive_path, &opts).unwrap();

        let target_root = dir.path().join("existing");
        fs::create_dir_all(&target_root).unwrap();
        let sentinel_path = target_root.join("sentinel.dat");
        fs::write(&sentinel_path, &sentinel).unwrap();

        // Refused without allow_overwrite, sentinel untouched
        let err = restore_node_backup(&archive_path, &target_root, &NodeRestoreOptions::default())
            .unwrap_err();
        prop_assert!(matches!(err, NodeBackupError::TargetNotEmpty(_)));
        prop_assert_eq!(fs::read(&sentinel_path).unwrap(), sentinel);

        // Allowed with allow_overwrite = true
        let overwrite_opts = NodeRestoreOptions {
            allow_overwrite: true,
            ..NodeRestoreOptions::default()
        };
        restore_node_backup(&archive_path, &target_root, &overwrite_opts).unwrap();
        prop_assert_eq!(fs::read(target_root.join("payload.json")).unwrap(), payload);
    }

    #[test]
    fn prop_verify_and_restore_reject_tampered_archive(
        node_id in arb_node_id(),
        payload in prop::collection::vec(any::<u8>(), 16..256),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let dir = tempdir().unwrap();
        let data_root = dir.path().join("data");
        fs::create_dir_all(&data_root).unwrap();
        fs::write(data_root.join("state.bin"), &payload).unwrap();

        let archive_path = dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id, 99);
        create_node_backup(&data_root, &archive_path, &opts).unwrap();

        let mut bytes = fs::read(&archive_path).unwrap();
        let idx = flip_idx.index(bytes.len());
        bytes[idx] ^= 0x01;
        fs::write(&archive_path, &bytes).unwrap();

        prop_assert!(verify_node_backup(&archive_path).is_err());

        let restore_root = dir.path().join("restored_tampered");
        prop_assert!(
            restore_node_backup(&archive_path, &restore_root, &NodeRestoreOptions::default())
                .is_err()
        );
        prop_assert!(!restore_root.exists());
    }

    #[test]
    fn prop_backup_respects_max_archive_bytes_ceiling(
        node_id in arb_node_id(),
        payload in prop::collection::vec(any::<u8>(), 32..128),
    ) {
        let dir = tempdir().unwrap();
        let data_root = dir.path().join("data");
        fs::create_dir_all(&data_root).unwrap();
        fs::write(data_root.join("data.bin"), &payload).unwrap();

        let archive_path = dir.path().join("tiny.idb2");
        let mut opts = NodeBackupOptions::new(node_id, 100);
        opts.max_archive_bytes = 8;
        let err = create_node_backup(&data_root, &archive_path, &opts).unwrap_err();
        let too_large = matches!(err, NodeBackupError::ArchiveTooLarge { .. });
        prop_assert!(too_large);
    }

    #[test]
    fn prop_compact_node_redb_stores_without_redb_is_noop(
        filename in arb_filename(),
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join(&filename);
        fs::write(&file_path, &bytes).unwrap();

        let report = compact_node_redb_stores(dir.path()).unwrap();
        prop_assert!(report.stores.is_empty());
        prop_assert_eq!(fs::read(&file_path).unwrap(), bytes);
    }
}
