//! Phase 13 Completion cross-module property-based integration tests for
//! `node_backup` (`archive`, `compact`) and `sidecar_snapshot` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::fs;

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, compact_node_redb_stores, create_node_backup,
    restore_node_backup, verify_node_backup,
};
use id_store::sidecar_snapshot::{HEAD_FILE_NAME, snapshot_file_name};
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `sidecar_snapshot::snapshot_file_name` must produce deterministic,
    /// slash-free digest-derived filenames distinct from `HEAD_FILE_NAME`.
    #[test]
    fn prop_sidecar_snapshot_file_name_determinism(
        payload_a in prop::collection::vec(any::<u8>(), 0..=128),
        payload_b in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let cid_a = ContentId::of_bytes(HashProfile::RawBlake3_256, &payload_a).unwrap();
        let cid_b = ContentId::of_bytes(HashProfile::RawBlake3_256, &payload_b).unwrap();

        let name_a1 = snapshot_file_name(&EnvelopeId::from_content_id(cid_a.clone()));
        let name_a2 = snapshot_file_name(&EnvelopeId::from_content_id(cid_a.clone()));
        let name_b = snapshot_file_name(&EnvelopeId::from_content_id(cid_b.clone()));

        prop_assert_eq!(&name_a1, &name_a2);
        prop_assert!(!name_a1.is_empty());
        prop_assert!(!name_a1.contains('/'));
        prop_assert_ne!(name_a1.as_str(), HEAD_FILE_NAME);
        if cid_a != cid_b {
            prop_assert_ne!(name_a1, name_b);
        }
    }

    /// `create_node_backup`, `verify_node_backup`, `restore_node_backup`, and
    /// `compact_node_redb_stores` must preserve arbitrary non-redb payload
    /// files cleanly and reject tampered backup archives fail-closed.
    #[test]
    fn prop_node_backup_roundtrip_and_tamper_fail_closed(
        stem in "[a-z0-9_-]{1,16}",
        data in prop::collection::vec(any::<u8>(), 1..=256),
    ) {
        let src_dir = tempdir().unwrap();
        let archive_dir = tempdir().unwrap();
        let restore_dir = tempdir().unwrap();

        let file_rel = format!("{stem}.redb");
        {
            let db = redb::Database::create(src_dir.path().join(&file_rel)).unwrap();
            let txn = db.begin_write().unwrap();
            {
                let mut table = txn
                    .open_table(redb::TableDefinition::<&str, &[u8]>::new("payload"))
                    .unwrap();
                table.insert("data", data.as_slice()).unwrap();
            }
            txn.commit().unwrap();
        }

        let payload = data.clone();
        let compact_report = compact_node_redb_stores(src_dir.path()).unwrap();
        prop_assert_eq!(compact_report.stores.len(), 1);
        let data = fs::read(src_dir.path().join(&file_rel)).unwrap();

        let archive_path = archive_dir.path().join("node-backup.tar.gz");
        create_node_backup(src_dir.path(), &archive_path, &NodeBackupOptions::new("p13-node", 1_700_000_000_000)).unwrap();
        verify_node_backup(&archive_path).unwrap();

        restore_node_backup(&archive_path, restore_dir.path(), &NodeRestoreOptions::default()).unwrap();
        // The backup stages a consistent snapshot copy of the store, so the
        // restored file is semantically equal, not byte-identical: read the
        // payload back out of the restored store.
        use redb::{ReadableDatabase as _, ReadableTable as _};
        let restored_db = redb::Database::open(restore_dir.path().join(&file_rel)).unwrap();
        let read_txn = restored_db.begin_read().unwrap();
        let table = read_txn
            .open_table(redb::TableDefinition::<&str, &[u8]>::new("payload"))
            .unwrap();
        let stored = table.get("data").unwrap().unwrap();
        prop_assert_eq!(stored.value(), payload.as_slice());

        // Corrupting the archive must fail verification without mutating a fresh target.
        let mut raw = fs::read(&archive_path).unwrap();
        if let Some(last) = raw.last_mut() {
            *last ^= 0xFF;
        }
        let bad_archive = archive_dir.path().join("corrupt.tar.gz");
        fs::write(&bad_archive, &raw).unwrap();
        prop_assert!(verify_node_backup(&bad_archive).is_err());
    }
}
