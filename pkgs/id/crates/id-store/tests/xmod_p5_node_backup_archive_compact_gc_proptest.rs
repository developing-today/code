//! Cross-module property-based integration tests for `node_backup` (`archive`,
//! `compact`) and `gc` (Phase 5, Run 32).
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use id_store::gc::{Budget, MANIFEST_SCHEMA, MemoryObjectStore, ObjectStore, StoreFault};
use id_store::reference_generation::PhysicalKey;
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, create_node_backup, restore_node_backup,
    verify_node_backup,
};
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn node_backup_create_verify_and_restore_round_trip(
        node_id in "[a-z0-9_-]{1,16}",
        created_at_ms in 1u64..1_000_000_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..256),
    ) {
        let src_dir = tempdir()?;
        let out_dir = tempdir()?;
        let dst_dir = tempdir()?;

        fs::write(src_dir.path().join("sample.bin"), &payload)?;

        let archive_path = out_dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        let summary = create_node_backup(src_dir.path(), &archive_path, &opts)?;
        prop_assert_eq!(summary.node_id, node_id);
        prop_assert_eq!(summary.archive_blake3.len(), 64);
        prop_assert_eq!(summary.manifest_digest.len(), 64);

        let verified = verify_node_backup(&archive_path)?;
        prop_assert_eq!(verified.archive_blake3, summary.archive_blake3);
        prop_assert_eq!(verified.archive_bytes, summary.archive_bytes);

        let restore_target = dst_dir.path().join("restored");
        let restored = restore_node_backup(
            &archive_path,
            &restore_target,
            &NodeRestoreOptions::default(),
        )?;
        prop_assert_eq!(restored.manifest_digest, summary.manifest_digest);
        let restored_bytes = fs::read(restore_target.join("sample.bin"))?;
        prop_assert_eq!(restored_bytes, payload);
    }

    #[test]
    fn memory_object_store_tracks_bytes_deletes_and_fault_injection(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        size_a in 1u64..1_000_000u64,
        size_b in 1u64..1_000_000u64,
        fail_count in 0usize..3,
    ) {
        prop_assume!(key_a != key_b);
        let key_a = PhysicalKey { content_id: key_a, generation: 0 };
        let key_b = PhysicalKey { content_id: key_b, generation: 0 };
        let mut store = MemoryObjectStore::new();
        store.put(key_a, size_a);
        store.put(key_b, size_b);
        prop_assert!(store.contains(&key_a), "assertion failed");
        prop_assert!(store.contains(&key_b), "assertion failed");
        prop_assert_eq!(store.stored_bytes(), size_a + size_b);

        store.fail_next_deletes(fail_count);
        for _ in 0..fail_count {
            let err = store.delete(&key_a);
            prop_assert_eq!(err, Err(StoreFault::Unavailable));
            prop_assert!(store.contains(&key_a), "assertion failed");
        }

        store.delete(&key_a).unwrap();
        prop_assert!(!store.contains(&key_a), "assertion failed");
        prop_assert_eq!(store.stored_bytes(), size_b);
        prop_assert_eq!(store.deletes_issued(), &[key_a]);

        let budget = Budget { objects: 1, bytes: size_b };
        prop_assert_eq!(budget.objects, 1);
        prop_assert!(!MANIFEST_SCHEMA.is_empty(), "assertion failed");
    }
}
