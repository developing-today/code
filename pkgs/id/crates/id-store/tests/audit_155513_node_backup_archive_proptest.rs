//! Property-based audit suite for `id_store::node_backup::archive`
//! (`pkgs/id/crates/id-store/src/node_backup/archive.rs`).
//!
//! Refs #22035.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T15:55:13Z,
//! local=2026-12-29T09:55:13-06:00.

use std::fs;

use id_core::game_persistence::InstancePersistencePolicy;
use id_store::instance_persistence::{DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore};
use id_store::node_backup::{
    NodeBackupError, NodeBackupOptions, NodeRestoreOptions, create_node_backup,
    restore_node_backup, verify_node_backup, verify_node_backup_with_bagit,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn pinned_policy(actor: [u8; 32]) -> InstancePersistencePolicy {
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "archive-audit-155513".to_owned(),
        pinned_by: actor,
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: false,
    }
}

fn seed_node_root(
    root: &std::path::Path,
    inst: &str,
    payload: &[u8],
    pinned: bool,
) -> Result<(), TestCaseError> {
    let gp_path = root.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME);
    let store = GamePersistenceStore::open(&gp_path)
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    let policy = if pinned {
        pinned_policy([7u8; 32])
    } else {
        InstancePersistencePolicy::default_autosaved()
    };
    store
        .create_instance(inst, "app-backup", "world-backup", policy, 1, 100)
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    store
        .put_autosave(inst, 1, 1, 1, payload, true, 101, None)
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_backup_verify_and_restore_roundtrip_preserves_stores_and_instances(
        node_id in "node-[a-z0-9]{2,10}",
        inst in "inst-[a-z0-9]{2,10}",
        payload in prop::collection::vec(any::<u8>(), 1..=96),
        created_at_ms in 1u64..1_000_000u64,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_root = dir.path().join("src");
        let dst_root = dir.path().join("dst");
        fs::create_dir(&src_root).map_err(|e| TestCaseError::fail(e.to_string()))?;
        seed_node_root(&src_root, &inst, &payload, false)?;

        let archive = dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        let summary = create_node_backup(&src_root, &archive, &opts)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(summary.node_id, node_id.clone());
        prop_assert!(summary.instances.contains(&inst));

        let verified = verify_node_backup(&archive)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(verified.archive_blake3, summary.archive_blake3);
        prop_assert_eq!(verified.manifest.node_id, node_id);

        let restored = restore_node_backup(&archive, &dst_root, &NodeRestoreOptions::default())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(restored.pinned_instances_demoted_to_autosaved, 0);
        prop_assert!(restored.stores_verified >= 1);

        let restored_store = GamePersistenceStore::open(dst_root.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (_, restored_payload) = restored_store
            .latest_autosave(&inst)
            .map_err(|e| TestCaseError::fail(e.to_string()))?
            .ok_or_else(|| TestCaseError::fail("missing restored autosave"))?;
        prop_assert_eq!(restored_payload, payload);
    }

    #[test]
    fn prop_restore_with_no_auto_pin_demotes_pinned_permanent_instances(
        inst in "pin-[a-z0-9]{2,10}",
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_root = dir.path().join("src");
        let dst_root = dir.path().join("dst");
        fs::create_dir(&src_root).map_err(|e| TestCaseError::fail(e.to_string()))?;
        seed_node_root(&src_root, &inst, &payload, true)?;

        let archive = dir.path().join("pinned.idb2");
        create_node_backup(&src_root, &archive, &NodeBackupOptions::new("node-pin", 500))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let restore_opts = NodeRestoreOptions {
            allow_overwrite: false,
            no_auto_pin: true,
            restore_mono_ms: 999,
            ..NodeRestoreOptions::default()
        };
        let summary = restore_node_backup(&archive, &dst_root, &restore_opts)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(summary.pinned_instances_demoted_to_autosaved, 1);

        let store = GamePersistenceStore::open(dst_root.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let rec = store
            .get_instance(&inst)
            .map_err(|e| TestCaseError::fail(e.to_string()))?
            .ok_or_else(|| TestCaseError::fail("missing restored instance"))?;
        prop_assert!(matches!(rec.policy, InstancePersistencePolicy::AutoSaved { .. }), "expected AutoSaved");
        let hist = store
            .policy_history(&inst)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(hist.len(), 1);
    }

    #[test]
    fn prop_restore_refuses_non_empty_target_without_allow_overwrite(
        marker in "[a-z0-9]{2,16}",
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_root = dir.path().join("src");
        let dst_root = dir.path().join("dst");
        fs::create_dir(&src_root).map_err(|e| TestCaseError::fail(e.to_string()))?;
        fs::create_dir(&dst_root).map_err(|e| TestCaseError::fail(e.to_string()))?;
        seed_node_root(&src_root, "inst-ov", b"payload", false)?;

        let keep = dst_root.join("existing.txt");
        fs::write(&keep, marker.as_bytes()).map_err(|e| TestCaseError::fail(e.to_string()))?;

        let archive = dir.path().join("ov.idb2");
        create_node_backup(&src_root, &archive, &NodeBackupOptions::new("node-ov", 10))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let res = restore_node_backup(&archive, &dst_root, &NodeRestoreOptions::default());
        prop_assert!(matches!(res, Err(NodeBackupError::TargetNotEmpty(_))), "expected TargetNotEmpty");
        let still = fs::read_to_string(&keep).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(still, marker);
    }

    #[test]
    fn prop_verify_and_restore_reject_bit_flipped_archive(
        flip_pos_pct in 0usize..100usize,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_root = dir.path().join("src");
        let dst_root = dir.path().join("dst");
        fs::create_dir(&src_root).map_err(|e| TestCaseError::fail(e.to_string()))?;
        seed_node_root(&src_root, "inst-flip", b"integrity-check", false)?;

        let archive = dir.path().join("flip.idb2");
        create_node_backup(&src_root, &archive, &NodeBackupOptions::new("node-flip", 20))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut raw = fs::read(&archive).map_err(|e| TestCaseError::fail(e.to_string()))?;
        if !raw.is_empty() {
            let idx = (raw.len().saturating_sub(1)).saturating_mul(flip_pos_pct) / 100;
            if let Some(byte) = raw.get_mut(idx) {
                *byte ^= 0x01;
            }
        }
        fs::write(&archive, &raw).map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert!(verify_node_backup(&archive).is_err());
        prop_assert!(restore_node_backup(&archive, &dst_root, &NodeRestoreOptions::default()).is_err());
        prop_assert!(!dst_root.exists());
    }

    #[test]
    fn prop_backup_with_bagit_companion_verifies_cleanly(
        inst in "bag-[a-z0-9]{2,10}",
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_root = dir.path().join("src");
        let bagit_dir = dir.path().join("bagit");
        fs::create_dir(&src_root).map_err(|e| TestCaseError::fail(e.to_string()))?;
        seed_node_root(&src_root, &inst, &payload, false)?;

        let archive = dir.path().join("bag.idb2");
        let mut opts = NodeBackupOptions::new("node-bag", 300);
        opts.write_bagit_dir = Some(bagit_dir.clone());
        let summary = create_node_backup(&src_root, &archive, &opts)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(summary.bagit_report.is_some());

        let verified = verify_node_backup_with_bagit(&archive, &bagit_dir)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(verified.archive_blake3, summary.archive_blake3);
        prop_assert!(verified.bagit_report.is_some());
    }
}
