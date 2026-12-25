#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::io::Cursor;

use id_core::game_persistence::{InstancePersistencePolicy, ReplayFrame, ReplayHeader};
use id_core::idbundle::{IdBundleError, IdBundleV2Writer};
use id_core::idbundle_v2::NODE_BACKUP_MANIFEST_ENTRY;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::instance_persistence::{DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore};

use super::*;

fn populate_sample_node(root: &std::path::Path) {
    let gp = GamePersistenceStore::open(root.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    gp.create_instance(
        "perm-chess-1",
        "chess",
        "world-chess",
        InstancePersistencePolicy::PinnedPermanent {
            pin_reason: "tournament-final".into(),
            pinned_by: [3_u8; 32],
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: true,
        },
        1,
        1_000,
    )
    .unwrap();
    gp.put_autosave(
        "perm-chess-1",
        10,
        1,
        1,
        b"chess-state-move-10",
        true,
        2_000,
        Some(1),
    )
    .unwrap();
    let init = b"init-fen";
    let hdr = ReplayHeader {
        instance_id: "perm-chess-1".into(),
        app_id: "chess".into(),
        app_version: "1.0.0".into(),
        world_id: "world-chess".into(),
        initial_seed: 99,
        initial_state_blake3: *blake3::hash(init).as_bytes(),
        players: vec!["alice".into(), "bob".into()],
        started_at_mono_ms: 1_000,
        keyframe_interval: 1,
    };
    gp.init_replay(&hdr, Some(init)).unwrap();
    let f0_state = b"after-e4";
    let f0_digest = *blake3::hash(f0_state).as_bytes();
    gp.append_replay_frame(
        "perm-chess-1",
        ReplayFrame {
            seq: 0,
            tick: 1,
            recorded_at_mono_ms: 1_500,
            actor_id: "alice".into(),
            action_json: r#"{"move":"e2e4"}"#.into(),
            post_state_blake3: f0_digest,
            keyframe_blob_id: Some(f0_digest),
        },
        Some(f0_state),
    )
    .unwrap();
    gp.seal_replay_segment("perm-chess-1", None).unwrap();
    drop(gp);

    let world_dir = root.join("worlds").join("world-chess");
    fs::create_dir_all(world_dir.join("modules")).unwrap();
    fs::write(
        world_dir.join("journal.jsonl"),
        "{\"seq\":1,\"op\":\"init\"}\n{\"seq\":2,\"op\":\"move\"}\n",
    )
    .unwrap();
    fs::write(
        world_dir.join("modules").join("chess.wasm"),
        b"fake-wasm-bytes",
    )
    .unwrap();
    fs::write(root.join("node.json"), r#"{"name":"alpha"}"#).unwrap();
}

#[test]
fn online_backup_bagit_verify_and_atomic_restore_preserve_full_parity() {
    let dir = tempfile::tempdir().unwrap();
    let src_root = dir.path().join("node-src");
    fs::create_dir_all(&src_root).unwrap();
    populate_sample_node(&src_root);

    let archive_path = dir.path().join("node-backup.idb2");
    let bag_dir = dir.path().join("bagit");
    let mut opts = NodeBackupOptions::new("node-alpha", 1_700_000_000_000);
    opts.write_bagit_dir = Some(bag_dir.clone());

    let summary = create_node_backup(&src_root, &archive_path, &opts).unwrap();
    assert_eq!(summary.node_id, "node-alpha");
    assert!(
        summary
            .stores
            .contains(&DEFAULT_GAME_PERSISTENCE_FILE_NAME.to_owned())
    );
    assert_eq!(summary.worlds, vec!["world-chess".to_owned()]);
    assert_eq!(summary.instances, vec!["perm-chess-1".to_owned()]);
    assert!(summary.bagit_report.is_some());

    let verified = verify_node_backup_with_bagit(&archive_path, &bag_dir).unwrap();
    assert_eq!(verified.manifest.manifest_digest, summary.manifest_digest);
    assert!(verified.bagit_report.is_some());

    // Restore to fresh target and verify byte/content parity.
    let dst_root = dir.path().join("node-dst");
    let restore =
        restore_node_backup(&archive_path, &dst_root, &NodeRestoreOptions::default()).unwrap();
    assert_eq!(restore.stores_verified, 1);
    assert_eq!(restore.pinned_instances_demoted_to_autosaved, 0);

    let restored_gp =
        GamePersistenceStore::open(dst_root.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let inst = restored_gp.get_instance("perm-chess-1").unwrap().unwrap();
    assert!(inst.policy.is_pinned_permanent());
    let (cp, bytes) = restored_gp
        .latest_autosave("perm-chess-1")
        .unwrap()
        .unwrap();
    assert_eq!(cp.seq, 1);
    assert_eq!(bytes, b"chess-state-move-10");
    assert_eq!(
        restored_gp
            .verify_replay("perm-chess-1")
            .unwrap()
            .frame_count,
        1
    );
    assert_eq!(
        fs::read_to_string(dst_root.join("worlds/world-chess/journal.jsonl")).unwrap(),
        fs::read_to_string(src_root.join("worlds/world-chess/journal.jsonl")).unwrap()
    );

    // Restore with `no_auto_pin = true` respects receiving host sovereignty!
    let dst_sovereign = dir.path().join("node-sovereign");
    let sov_opts = NodeRestoreOptions {
        allow_overwrite: false,
        no_auto_pin: true,
        restore_mono_ms: 9_999,
        ..NodeRestoreOptions::default()
    };
    let sov_res = restore_node_backup(&archive_path, &dst_sovereign, &sov_opts).unwrap();
    assert_eq!(sov_res.pinned_instances_demoted_to_autosaved, 1);
    let sov_gp =
        GamePersistenceStore::open(dst_sovereign.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let sov_inst = sov_gp.get_instance("perm-chess-1").unwrap().unwrap();
    assert!(!sov_inst.policy.is_pinned_permanent());
    assert_eq!(sov_gp.policy_history("perm-chess-1").unwrap().len(), 1);
}

#[test]
fn tampered_truncated_or_traversal_archive_fails_closed_leaving_target_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let src_root = dir.path().join("src");
    fs::create_dir_all(&src_root).unwrap();
    populate_sample_node(&src_root);

    let archive_path = dir.path().join("good.idb2");
    let opts = NodeBackupOptions::new("node-alpha", 1_700_000_000_000);
    create_node_backup(&src_root, &archive_path, &opts).unwrap();

    // Prepare pre-existing target sentinel file that MUST remain 100% untouched.
    let target = dir.path().join("existing-target");
    fs::create_dir_all(&target).unwrap();
    let sentinel = target.join("sentinel.txt");
    fs::write(&sentinel, b"DO-NOT-TOUCH").unwrap();

    let overwrite_opts = NodeRestoreOptions {
        allow_overwrite: true,
        ..NodeRestoreOptions::default()
    };

    // 1. Tampered payload byte -> fails closed, target untouched.
    let mut tampered = fs::read(&archive_path).unwrap();
    let mid = tampered.len() / 2;
    tampered[mid] ^= 0xff;
    let tampered_path = dir.path().join("tampered.idb2");
    fs::write(&tampered_path, &tampered).unwrap();
    assert!(restore_node_backup(&tampered_path, &target, &overwrite_opts).is_err());
    assert_eq!(fs::read(&sentinel).unwrap(), b"DO-NOT-TOUCH");

    // 2. Truncated archive -> fails closed, target untouched.
    let truncated_path = dir.path().join("truncated.idb2");
    let full = fs::read(&archive_path).unwrap();
    fs::write(&truncated_path, &full[..full.len() - 12]).unwrap();
    assert!(restore_node_backup(&truncated_path, &target, &overwrite_opts).is_err());
    assert_eq!(fs::read(&sentinel).unwrap(), b"DO-NOT-TOUCH");

    // 3. Archive containing a corrupt `.redb` payload fails pre-swap verification -> target untouched!
    let corrupt_redb_path = dir.path().join("corrupt-redb.idb2");
    let fake_redb = b"definitely-not-a-valid-redb-file".to_vec();
    let entry = id_core::idbundle_v2::NodeBackupManifestEntry {
        name: "bad.redb".into(),
        media_type: "application/octet-stream".into(),
        length: fake_redb.len() as u64,
        blake3: blake3::hash(&fake_redb).to_hex().to_string(),
        kind: id_core::idbundle_v2::BackupEntryKind::RedbStore,
    };
    let manifest = id_core::idbundle_v2::NodeBackupManifest::build(
        "node-bad",
        "bkp-bad",
        1,
        vec!["bad.redb".into()],
        Vec::new(),
        Vec::new(),
        vec![entry],
    )
    .unwrap();
    let mbytes = serde_json::to_vec(&manifest).unwrap();
    let mut raw = Vec::new();
    let mut w = IdBundleV2Writer::new(&mut raw).unwrap();
    w.add_entry(
        "bad.redb",
        "application/octet-stream",
        fake_redb.len() as u64,
        Cursor::new(&fake_redb),
    )
    .unwrap();
    w.add_entry(
        NODE_BACKUP_MANIFEST_ENTRY,
        "application/json",
        mbytes.len() as u64,
        Cursor::new(&mbytes),
    )
    .unwrap();
    let _ = w.finish().unwrap();
    fs::write(&corrupt_redb_path, &raw).unwrap();
    let err = restore_node_backup(&corrupt_redb_path, &target, &overwrite_opts).unwrap_err();
    assert!(matches!(err, NodeBackupError::Redb { .. }));
    assert_eq!(fs::read(&sentinel).unwrap(), b"DO-NOT-TOUCH");

    // 4. Writer itself refuses path traversal at pack time.
    let mut scratch = Vec::new();
    let mut w2 = IdBundleV2Writer::new(&mut scratch).unwrap();
    let trav = w2.add_entry("../escape.txt", "text/plain", 3, Cursor::new(b"abc"));
    assert!(matches!(trav, Err(IdBundleError::UnsafeEntryName(_))));
}

#[test]
fn real_redb_compaction_reclaims_space_and_preserves_remaining_data() {
    const TEST_TABLE: TableDefinition<'static, u64, &'static [u8]> =
        TableDefinition::new("compact_test_v1");

    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("bloat.redb");

    // Populate with substantial payload data, then delete most entries so redb has reclaimable pages.
    {
        let db = Database::create(&db_path).unwrap();
        let big_val = vec![0xab_u8; 32 * 1024];
        let txn = db.begin_write().unwrap();
        {
            let mut tbl = txn.open_table(TEST_TABLE).unwrap();
            for k in 0..80_u64 {
                tbl.insert(k, big_val.as_slice()).unwrap();
            }
        }
        txn.commit().unwrap();

        let txn2 = db.begin_write().unwrap();
        {
            let mut tbl = txn2.open_table(TEST_TABLE).unwrap();
            for k in 1..80_u64 {
                let _ = tbl.remove(k).unwrap();
            }
        }
        txn2.commit().unwrap();
    }

    let report = compact_node_redb_stores(dir.path()).unwrap();
    assert_eq!(report.stores.len(), 1);
    let store_rep = &report.stores[0];
    assert!(store_rep.compacted);
    assert!(
        store_rep.after_bytes < store_rep.before_bytes,
        "expected compaction to shrink {} -> {}",
        store_rep.before_bytes,
        store_rep.after_bytes
    );
    assert!(store_rep.bytes_reclaimed > 0);

    // Remaining row 0 is still intact after compaction!
    let db = Database::open(&db_path).unwrap();
    let read = db.begin_read().unwrap();
    let tbl = read.open_table(TEST_TABLE).unwrap();
    assert_eq!(tbl.get(0).unwrap().unwrap().value().len(), 32 * 1024);
    assert!(tbl.get(1).unwrap().is_none());
}

#[test]
fn bagit_binding_rejects_cross_archive_swap_and_bagit_tampering() {
    let dir = tempfile::tempdir().unwrap();
    let src_a = dir.path().join("node-a");
    let src_b = dir.path().join("node-b");
    fs::create_dir_all(&src_a).unwrap();
    fs::create_dir_all(&src_b).unwrap();
    populate_sample_node(&src_a);
    populate_sample_node(&src_b);
    fs::write(src_b.join("node.json"), r#"{"name":"beta-different"}"#).unwrap();

    let archive_a = dir.path().join("a.idb2");
    let bag_a = dir.path().join("bag-a");
    let mut opts_a = NodeBackupOptions::new("node-a", 1_700_000_000_000);
    opts_a.write_bagit_dir = Some(bag_a.clone());
    create_node_backup(&src_a, &archive_a, &opts_a).unwrap();

    let archive_b = dir.path().join("b.idb2");
    let bag_b = dir.path().join("bag-b");
    let mut opts_b = NodeBackupOptions::new("node-b", 1_700_000_000_001);
    opts_b.write_bagit_dir = Some(bag_b.clone());
    create_node_backup(&src_b, &archive_b, &opts_b).unwrap();

    // Cross-archive BagIt swap MUST fail closed!
    let swap_err = verify_node_backup_with_bagit(&archive_a, &bag_b).unwrap_err();
    assert!(matches!(
        swap_err,
        NodeBackupError::BagIt(id_core::idbundle_v2::BagItError::DigestMismatch { .. })
    ));

    // Tampered BagIt manifest/payload MUST fail closed (kills M11!).
    let bag_payload = bag_a.join("data").join("a.idb2");
    let mut bytes = fs::read(&bag_payload).unwrap();
    bytes[0] ^= 0xff;
    fs::write(&bag_payload, &bytes).unwrap();
    let tamper_err = verify_node_backup_with_bagit(&archive_a, &bag_a).unwrap_err();
    assert!(matches!(
        tamper_err,
        NodeBackupError::BagIt(id_core::idbundle_v2::BagItError::DigestMismatch { .. })
    ));
}

#[test]
fn restore_rejects_dangling_symlink_target_and_framed_media_type_tamper() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    populate_sample_node(&src);

    let archive = dir.path().join("good.idb2");
    let opts = NodeBackupOptions::new("node-alpha", 1_700_000_000_000);
    create_node_backup(&src, &archive, &opts).unwrap();

    // Dangling symlink at target_root MUST fail closed up-front with UnsafePath!
    #[cfg(unix)]
    {
        let dangling = dir.path().join("dangling-target");
        let missing_outside = dir.path().join("does-not-exist-outside");
        std::os::unix::fs::symlink(&missing_outside, &dangling).unwrap();
        let overwrite = NodeRestoreOptions {
            allow_overwrite: true,
            ..NodeRestoreOptions::default()
        };
        let err = restore_node_backup(&archive, &dangling, &overwrite).unwrap_err();
        assert!(
            matches!(err, NodeBackupError::UnsafePath(_)),
            "expected UnsafePath for dangling symlink, got {err:?}"
        );
    }

    // Flipping 1 byte inside an entry's framed media_type MUST be rejected by BOTH
    // verify_node_backup and restore_node_backup, leaving target sentinel 100% untouched!
    let target = dir.path().join("live-target");
    fs::create_dir_all(&target).unwrap();
    let sentinel = target.join("sentinel.txt");
    fs::write(&sentinel, b"UNTOUCHED").unwrap();

    let mut flipped = fs::read(&archive).unwrap();
    let needle = b"application/octet-stream";
    let pos = flipped
        .windows(needle.len())
        .position(|w| w == needle)
        .unwrap();
    flipped[pos] ^= 0x01;
    let flipped_path = dir.path().join("flipped-media-type.idb2");
    fs::write(&flipped_path, &flipped).unwrap();

    assert!(verify_node_backup(&flipped_path).is_err());
    let overwrite = NodeRestoreOptions {
        allow_overwrite: true,
        ..NodeRestoreOptions::default()
    };
    assert!(restore_node_backup(&flipped_path, &target, &overwrite).is_err());
    assert_eq!(fs::read(&sentinel).unwrap(), b"UNTOUCHED");
}

/// #30278: blob-migration sidecars (`hash.metadata` head and
/// `hash.metadata.<hex>` snapshots) enter the archive and round-trip
/// through restore; lookalike names do not.
#[test]
fn backup_includes_blob_migration_sidecar_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let src_root = dir.path().join("node-src");
    fs::create_dir_all(&src_root).unwrap();
    fs::write(src_root.join("node.json"), r#"{"name":"alpha"}"#).unwrap();
    let snapshot_name = format!("hash.metadata.{}", "ab".repeat(32));
    fs::write(src_root.join("hash.metadata"), b"head-bytes").unwrap();
    fs::write(src_root.join(&snapshot_name), b"snapshot-bytes").unwrap();
    fs::write(src_root.join("hash.metadata.nothex"), b"nope").unwrap();
    fs::write(src_root.join("other.metadata"), b"nope").unwrap();

    let archive_path = dir.path().join("node-backup.idb2");
    let opts = NodeBackupOptions::new("node-alpha", 1_700_000_000_000);
    create_node_backup(&src_root, &archive_path, &opts).unwrap();

    let verified = verify_node_backup(&archive_path).unwrap();
    let names: Vec<&str> = verified
        .manifest
        .entries
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert!(names.contains(&"hash.metadata"), "{names:?}");
    assert!(names.contains(&snapshot_name.as_str()), "{names:?}");
    assert!(!names.contains(&"hash.metadata.nothex"), "{names:?}");
    assert!(!names.contains(&"other.metadata"), "{names:?}");

    let dst_root = dir.path().join("node-dst");
    restore_node_backup(&archive_path, &dst_root, &NodeRestoreOptions::default()).unwrap();
    assert_eq!(
        fs::read(dst_root.join("hash.metadata")).unwrap(),
        b"head-bytes"
    );
    assert_eq!(
        fs::read(dst_root.join(&snapshot_name)).unwrap(),
        b"snapshot-bytes"
    );
}
