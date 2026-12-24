//! Cross-module property-based integration tests covering `content_store`,
//! `default_home_store`, `node_backup::archive`, and `node_backup::compact`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;
use tempfile::tempdir;

use id_store::content_store::{ContentStoreConfig, DEFAULT_MAX_OBJECT_BYTES};
use id_store::default_home_store::{
    DEFAULT_HOME_STORE_FILE_NAME, DefaultHomeSnapshot, DefaultHomeStore,
};
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, compact_node_redb_stores, compact_redb_file,
    create_node_backup, restore_node_backup, verify_node_backup,
};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn default_home_store_route_state_tofu_backup_verify_restore_and_compact_roundtrip(
        ns_key in "[a-z][a-z0-9_-]{2,14}",
        payload in prop::collection::vec(any::<u8>(), 1..256),
        host_port in "[a-z]{3,10}\\.local:1965",
        fingerprint in "[0-9a-f]{16,32}",
        node_id in "node-[a-z0-9]{3,10}",
        created_at_ms in 1_700_000_000_000u64..1_800_000_000_000u64,
    ) {
        let dir = tempdir().unwrap();
        let data_root = dir.path().join("node-data");
        std::fs::create_dir_all(&data_root).unwrap();
        let store_path = data_root.join(DEFAULT_HOME_STORE_FILE_NAME);

        // Open DefaultHomeStore, write route state and TOFU pin, and verify journal integrity.
        {
            let store = DefaultHomeStore::open(&store_path, None).unwrap();
            // Current contract: mutations require an initialized store;
            // `open` alone does not set the initialized marker, so seed
            // first (the production `load_or_seed` first-boot path).
            let seed = DefaultHomeSnapshot {
                qotd_quotes: Vec::new(),
                stream_entries: Vec::new(),
                next_stream_id: 1,
                sessions: Vec::new(),
                next_session_num: 1,
                scoped_hashes: std::collections::BTreeMap::new(),
                carrier_signing_key_bytes: [7u8; 32],
                tofu_pins: std::collections::BTreeMap::new(),
                revoked_caps: std::collections::BTreeSet::new(),
                recommendation_edges: Vec::new(),
                route_states: std::collections::BTreeMap::new(),
                journal_seq: 0,
                journal_head_hash: [0u8; 32],
            };
            store.load_or_seed(seed).unwrap();
            store.save_route_state(&ns_key, &payload).unwrap();
            prop_assert_eq!(store.load_route_state(&ns_key).unwrap(), Some(payload.clone()));
            store.pin_tofu(&host_port, &fingerprint).unwrap();

            // Empty route-state namespace is rejected fail-closed.
            prop_assert!(store.save_route_state("   ", &payload).is_err(), "assertion failed");
            prop_assert!(store.delete_route_state("").is_err(), "assertion failed");

            let seq = store.verify_journal().unwrap();
            prop_assert!(seq >= 2, "assertion failed");
        }

        // Compact the redb file and node root; both must succeed cleanly.
        let file_compact = compact_redb_file(&store_path).unwrap();
        prop_assert!(file_compact.before_bytes > 0, "assertion failed");
        prop_assert!(file_compact.after_bytes > 0, "assertion failed");

        let node_compact = compact_node_redb_stores(&data_root).unwrap();
        prop_assert_eq!(node_compact.stores.len(), 1);

        // Create and verify an IDBUNDLE/2 online node backup.
        let archive_path = dir.path().join("backup.idb2");
        let backup_opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        let summary = create_node_backup(&data_root, &archive_path, &backup_opts).unwrap();
        prop_assert_eq!(summary.node_id, node_id);
        prop_assert!(summary.entry_count >= 2, "assertion failed");
        prop_assert!(summary.archive_bytes > 0, "assertion failed");

        let verified = verify_node_backup(&archive_path).unwrap();
        prop_assert_eq!(verified.archive_blake3, summary.archive_blake3);
        prop_assert_eq!(verified.archive_bytes, summary.archive_bytes);

        // Atomically restore into a fresh target root and verify persisted state survived intact.
        let restore_root = dir.path().join("restored-node");
        let restore_opts = NodeRestoreOptions::default();
        let restore_summary = restore_node_backup(&archive_path, &restore_root, &restore_opts).unwrap();
        prop_assert!(restore_summary.restored_entries >= 1, "assertion failed");

        let restored_store = DefaultHomeStore::open(
            restore_root.join(DEFAULT_HOME_STORE_FILE_NAME),
            None,
        )
        .unwrap();
        prop_assert_eq!(restored_store.load_route_state(&ns_key).unwrap(), Some(payload));
        prop_assert!(restored_store.verify_journal().unwrap() >= 2, "assertion failed");

        // ContentStoreConfig default max_object_bytes matches exported constant.
        let cfg = ContentStoreConfig::default();
        prop_assert_eq!(cfg.max_object_bytes, DEFAULT_MAX_OBJECT_BYTES);
    }
}
