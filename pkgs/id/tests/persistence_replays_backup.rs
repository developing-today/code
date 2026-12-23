//! Cross-crate end-to-end integration tests for Milestone R24-M2:
//! Unified Persistence — Auto-Save, Deterministic Replays, Streaming
//! `IDBUNDLE/2` Online Backup (`#22035`) + Real `redb` Compaction + Hosted
//! Backup Sync, and Permanent Game-Instance Persistence (`#22304`, `#18437`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_caps::lease_policy::{LeasePolicyError, OwnershipScope};
use id_core::game_persistence::{
    GamePersistenceError, InstancePersistencePolicy, PolicyTransitionKind, ReplayHeader,
    verify_replay_tape,
};
use id_core::idbundle::{IdBundleError, IdBundleV2Writer};
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::BlobObjectStore;
use id_store::graph_gc::{PartitionGcBarrier, PeerReplicaId};
use id_store::instance_persistence::{
    CoordinatorError, DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore,
    GamePersistenceStoreError, InstanceLifecycleCoordinator,
};
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, compact_node_redb_stores, create_node_backup,
    restore_node_backup, verify_node_backup_with_bagit,
};
use id_store::session_replay::replay_session;
#[cfg(feature = "web")]
use id_worlds::instance_persistence::HostedBackupSyncClient;
use id_worlds::instance_persistence::{
    AutoSaveScheduler, ReplayRecorder, WorldPersistenceError, assert_policy_ownership_invariant,
    policy_durability_ownership_scope,
};
use id_worlds::instance_pool::DrainCheckpointHook;

/// Scenario 1: `Ephemeral` lease expiry -> tombstone -> grace -> peer ack -> GC
/// reclaim vs `PinnedPermanent` GC immunity + `OwnershipScope::LocalOwner`
/// non-expiring check + audited demotion.
#[test]
fn scenario1_ephemeral_gc_reclaim_vs_pinned_permanent_immunity_and_local_owner_invariant() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerReplicaId::new("hosted-replica-1").unwrap();

    let eph = InstancePersistencePolicy::Ephemeral {
        session_lease_ttl_ms: 8_000,
        grace_after_close_ms: 4_000,
    };
    let perm = InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "world-championship-final".into(),
        pinned_by: [0x42_u8; 32],
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    };

    // Explicitly verify Pass 4 Hard Local-First Non-Expiring Ownership Invariant via id-caps.
    assert_eq!(
        policy_durability_ownership_scope(&perm),
        OwnershipScope::LocalOwner
    );
    assert_eq!(
        OwnershipScope::LocalOwner.require_lease_domain(),
        Err(LeasePolicyError::LocalOwnershipCannotExpire {
            scope: OwnershipScope::LocalOwner
        })
    );
    assert_policy_ownership_invariant(&perm).unwrap();
    assert_policy_ownership_invariant(&eph).unwrap();

    let store =
        GamePersistenceStore::open(dir.path().join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let blob_store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
    let barrier = PartitionGcBarrier::new(4_000, vec![peer.clone()]);
    let mut coord = InstanceLifecycleCoordinator::new(
        store,
        blob_store,
        barrier,
        SigningKey::from_bytes(&[7_u8; 32]),
        "e2e-node",
        LogicalGraphId::new([9_u8; 32]),
    );

    coord
        .register_instance("inst-eph-1", "tic-tac-toe", "world-ttt", eph, 1, 1_000)
        .unwrap();
    coord
        .register_instance("inst-perm-1", "chess", "world-chess", perm, 1, 1_000)
        .unwrap();

    coord
        .record_autosave(
            "inst-eph-1",
            1,
            1,
            1,
            b"ephemeral-snapshot",
            false,
            2_000,
            Some(1),
            1,
        )
        .unwrap();
    coord
        .record_autosave(
            "inst-perm-1",
            1,
            1,
            1,
            b"permanent-snapshot-1",
            false,
            2_000,
            Some(1),
            1,
        )
        .unwrap();
    coord
        .record_autosave(
            "inst-perm-1",
            2,
            1,
            1,
            b"permanent-snapshot-2",
            true,
            3_000,
            Some(2),
            1,
        )
        .unwrap();

    // Expire ephemeral instance once past 1_000 + 8_000 = 9_000.
    assert_eq!(
        coord
            .expire_ephemeral_instance("inst-eph-1", 9_500, 1, false)
            .unwrap(),
        1
    );

    // Blocked during grace window (9_500 + 4_000 = 13_500).
    assert_eq!(coord.run_gc_sweep(13_000).unwrap().objects_collected, 0);
    // Blocked after grace window while peer has not acked epoch 1.
    assert_eq!(coord.run_gc_sweep(20_000).unwrap().objects_collected, 0);

    // Once peer acks epoch 1, ephemeral blob is reclaimed; permanent blobs stay 100% immune.
    coord.record_peer_frontier_ack(&peer, 1).unwrap();
    let sweep = coord.run_gc_sweep(20_000).unwrap();
    assert_eq!(sweep.objects_collected, 1);
    assert_eq!(sweep.retained.len(), 2);

    // Silent demotion fails closed; explicit audited demotion succeeds and records audit trail.
    assert!(matches!(
        coord.store().transition_policy(
            "inst-perm-1",
            InstancePersistencePolicy::default_autosaved(),
            "silent-attempt",
            [0x42_u8; 32],
            false,
            25_000,
        ),
        Err(GamePersistenceStoreError::Contract(
            GamePersistenceError::DemotionNotAuthorized { .. }
        ))
    ));
    let (_, demoted) = coord
        .demote_policy(
            "inst-perm-1",
            &InstancePersistencePolicy::Ephemeral {
                session_lease_ttl_ms: 1_000,
                grace_after_close_ms: 4_000,
            },
            "archived-to-cold-backup",
            [0x42_u8; 32],
            25_000,
            2,
        )
        .unwrap();
    assert_eq!(demoted.kind, PolicyTransitionKind::AuditedDemote);

    coord
        .expire_ephemeral_instance("inst-perm-1", 27_000, 2, false)
        .unwrap();
    coord.record_peer_frontier_ack(&peer, 2).unwrap();
    let sweep2 = coord.run_gc_sweep(35_000).unwrap();
    assert_eq!(sweep2.objects_collected, 2);

    // Suppress unused import warning on CoordinatorError by verifying CannotExpire on unknown.
    assert!(matches!(
        coord.expire_ephemeral_instance("missing", 40_000, 3, true),
        Err(CoordinatorError::Store(
            GamePersistenceStoreError::InstanceNotFound(_)
        ))
    ));
}

/// Scenario 2: `AutoSaved` crash recovery + stale-epoch & stale-seq fence
/// rejection + rolling pruning + M1 `DrainCheckpointHook`.
#[test]
fn scenario2_autosave_crash_recovery_fencing_and_rolling_pruning() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join(DEFAULT_GAME_PERSISTENCE_FILE_NAME);

    {
        let store = GamePersistenceStore::open(&db_path).unwrap();
        let policy = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 5,
            autosave_interval_ms: 2_000,
            keep_latest_checkpoints: 2,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 500,
        };
        store
            .create_instance("inst-colony", "colony", "world-col", policy, 2, 100)
            .unwrap();

        let mut sched = AutoSaveScheduler::new();
        assert!(
            sched
                .maybe_autosave(&store, "inst-colony", 1, 1, 2, b"tick-1", false, 1_000)
                .unwrap()
                .is_some()
        );
        // Debounced save skipped.
        assert!(
            sched
                .maybe_autosave(&store, "inst-colony", 3, 1, 2, b"tick-3", false, 1_500)
                .unwrap()
                .is_none()
        );
        // Milestone saved.
        assert!(
            sched
                .maybe_autosave(&store, "inst-colony", 6, 1, 2, b"tick-6-ms", true, 2_000)
                .unwrap()
                .is_some()
        );
        // Tick-triggered saves push seq 1 out of rolling window (keep_latest = 2).
        assert!(
            sched
                .maybe_autosave(&store, "inst-colony", 12, 1, 2, b"tick-12", false, 3_000)
                .unwrap()
                .is_some()
        );
        let pruned_out = sched
            .maybe_autosave(&store, "inst-colony", 18, 1, 3, b"tick-18", false, 4_000)
            .unwrap()
            .unwrap();
        assert_eq!(pruned_out.pruned_checkpoints.len(), 1);
        assert_eq!(pruned_out.pruned_checkpoints[0].seq, 1);

        // Stale write_lease_epoch rejected fail-closed with zero mutation.
        let stale_epoch = sched.maybe_autosave(
            &store,
            "inst-colony",
            25,
            1,
            2,
            b"stale-writer",
            true,
            5_000,
        );
        assert!(matches!(
            stale_epoch,
            Err(WorldPersistenceError::Contract(
                GamePersistenceError::StaleWriteEpoch {
                    presented: 2,
                    active: 3
                }
            ))
        ));

        // Stale seq rejected fail-closed with zero mutation.
        let stale_seq =
            store.put_autosave("inst-colony", 25, 1, 3, b"stale-seq", false, 5_000, Some(4));
        assert!(matches!(
            stale_seq,
            Err(GamePersistenceStoreError::Contract(
                GamePersistenceError::StaleCheckpointSeq {
                    presented: 4,
                    latest: 4
                }
            ))
        ));

        // M1 DrainCheckpointHook commits final milestone checkpoint cleanly before teardown.
        let hook = DrainCheckpointHook {
            world_name: "world-col".into(),
            instance_id: "inst-colony".into(),
            last_sequence: 20,
            graph_head: [0x55_u8; 32],
        };
        let drain_cp = sched
            .handle_drain_checkpoint_hook(&store, &hook, 1, 3, b"drain-final-state", 6_000)
            .unwrap();
        assert_eq!(drain_cp.seq, 5);
        assert!(drain_cp.milestone);
    }

    // Cold crash-recovery reopen verifies exact final state & retained milestones.
    let reopened = GamePersistenceStore::open(&db_path).unwrap();
    let (latest, bytes) = reopened.latest_autosave("inst-colony").unwrap().unwrap();
    assert_eq!(latest.seq, 5);
    assert_eq!(bytes, b"drain-final-state");
    let retained_seqs: Vec<u64> = reopened
        .list_autosaves("inst-colony")
        .unwrap()
        .into_iter()
        .map(|c| c.seq)
        .collect();
    assert_eq!(retained_seqs, vec![2, 3, 4, 5]);
}

/// Scenario 3: Deterministic replay capture -> `session_replay::replay_session`
/// -> off-boundary seek -> tamper refusal.
#[test]
fn scenario3_deterministic_replay_capture_session_replay_seek_and_tamper_refusal() {
    let store = GamePersistenceStore::in_memory().unwrap();
    store
        .create_instance(
            "match-e2e",
            "chess",
            "world-chess",
            InstancePersistencePolicy::default_autosaved(),
            1,
            500,
        )
        .unwrap();

    let init = b"initial-chess-board";
    let header = ReplayHeader {
        instance_id: "match-e2e".into(),
        app_id: "chess".into(),
        app_version: "1.0.0".into(),
        world_id: "world-chess".into(),
        initial_seed: 2026,
        initial_state_blake3: *blake3::hash(init).as_bytes(),
        players: vec!["alice".into(), "bob".into()],
        started_at_mono_ms: 1_000,
        keyframe_interval: 3,
    };

    let mut recorder = ReplayRecorder::start(&store, &header, init, 4).unwrap();
    for seq in 0..9_u64 {
        let post = format!("chess-board-after-ply-{seq}").into_bytes();
        let actor = if seq % 2 == 0 { "alice" } else { "bob" };
        let _ = recorder
            .record_action(
                &store,
                (seq + 1) * 10,
                1_000 + seq * 200,
                actor,
                format!(r#"{{"ply":{seq}}}"#),
                &post,
                false,
            )
            .unwrap();
    }
    let _ = recorder
        .flush_segment(&store, Some(b"segment-tail-audit"))
        .unwrap();

    let report = store.verify_replay("match-e2e").unwrap();
    assert_eq!(report.frame_count, 9);
    assert_eq!(report.segment_count, 3);
    assert_eq!(report.keyframe_count, 3); // seq 0, 3, 6

    // Export CheckpointEvent chain and verify with `session_replay::replay_session` (out-of-order!).
    let owner = p2panda_core::SigningKey::from_bytes(&[15_u8; 32]);
    let events = store
        .export_session_checkpoint_events("match-e2e", &owner)
        .unwrap();
    assert_eq!(events.len(), 3);
    let session = replay_session(vec![
        events[2].clone(),
        events[0].clone(),
        events[1].clone(),
    ])
    .unwrap();
    assert_eq!(session.segments, 3);
    assert_eq!(session.frames, 9);

    // Off-boundary seek to seq 8 -> nearest keyframe is seq 6 + tail [7, 8].
    let seek = store.seek_replay_by_seq("match-e2e", 8).unwrap();
    assert_eq!(seek.base_keyframe_seq, Some(6));
    assert_eq!(seek.tail_frames.len(), 2);
    assert_eq!(seek.tail_frames[0].seq, 7);
    assert_eq!(seek.tail_frames[1].seq, 8);

    // Tampered action rejected fail-closed by pure verifier.
    let mut tampered_frames = store.list_replay_frames("match-e2e").unwrap();
    let segments = store.list_replay_segments("match-e2e").unwrap();
    tampered_frames[4].action_json = r#"{"ply":9999}"#.into();
    let err = verify_replay_tape(&header, &tampered_frames, &segments, |id| {
        store.get_blob_verified(&id).ok().flatten()
    })
    .unwrap_err();
    assert!(matches!(
        err,
        GamePersistenceError::ReplaySegmentMismatch { segment_seq: 1, .. }
    ));
}

/// Scenario 4: Streaming `IDBUNDLE/2` whole-node backup (+ `BagIt`) ->
/// tamper/truncation/path-traversal fail-closed (target untouched!) -> atomic
/// restore -> byte/content parity -> real `redb::Database::compact()`.
#[test]
fn scenario4_streaming_idbundle_v2_backup_bagit_fail_closed_restore_and_real_redb_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let node_src = dir.path().join("node-src");
    fs::create_dir_all(node_src.join("worlds/chess-main")).unwrap();
    fs::write(
        node_src.join("worlds/chess-main/journal.jsonl"),
        "{\"seq\":1,\"op\":\"start\"}\n",
    )
    .unwrap();

    // Populate `.game-persistence.redb` with substantial blobs so compaction has real work too.
    let gp_path = node_src.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME);
    {
        let gp = GamePersistenceStore::open(&gp_path).unwrap();
        gp.create_instance(
            "perm-1",
            "chess",
            "chess-main",
            InstancePersistencePolicy::PinnedPermanent {
                pin_reason: "hall-of-fame".into(),
                pinned_by: [8_u8; 32],
                preserve_full_replay: true,
                preserve_all_checkpoints: true,
                replicate_to_hosted: true,
            },
            1,
            1_000,
        )
        .unwrap();
        gp.put_autosave(
            "perm-1",
            10,
            1,
            1,
            b"hall-of-fame-state",
            true,
            2_000,
            Some(1),
        )
        .unwrap();
    }

    // Add a bloated `.redb` file to prove real `redb::Database::compact()` shrinks it!
    let bloat_db = node_src.join("compaction-probe.redb");
    {
        const T: redb::TableDefinition<'static, u64, &'static [u8]> =
            redb::TableDefinition::new("probe_v1");
        let db = redb::Database::create(&bloat_db).unwrap();
        let big = vec![0xcd_u8; 32 * 1024];
        let w = db.begin_write().unwrap();
        {
            let mut tbl = w.open_table(T).unwrap();
            for i in 0..64_u64 {
                tbl.insert(i, big.as_slice()).unwrap();
            }
        }
        w.commit().unwrap();
        let w2 = db.begin_write().unwrap();
        {
            let mut tbl = w2.open_table(T).unwrap();
            for i in 1..64_u64 {
                let _ = tbl.remove(i).unwrap();
            }
        }
        w2.commit().unwrap();
    }

    let archive = dir.path().join("node.idb2");
    let bag_dir = dir.path().join("bag");
    let mut opts = NodeBackupOptions::new("node-e2e", 1_700_000_000_000);
    opts.write_bagit_dir = Some(bag_dir.clone());
    let summary = create_node_backup(&node_src, &archive, &opts).unwrap();
    assert!(summary.bagit_report.is_some());

    let verified = verify_node_backup_with_bagit(&archive, &bag_dir).unwrap();
    assert_eq!(verified.manifest.manifest_digest, summary.manifest_digest);

    // Pre-existing target sentinel MUST remain untouched on tamper/truncation/traversal!
    let target = dir.path().join("existing-node");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("keep.txt"), b"UNTOUCHED").unwrap();
    let overwrite_opts = NodeRestoreOptions {
        allow_overwrite: true,
        ..NodeRestoreOptions::default()
    };

    let mut tampered = fs::read(&archive).unwrap();
    let half = tampered.len() / 2;
    tampered[half] ^= 0xaa;
    let tampered_file = dir.path().join("tampered.idb2");
    fs::write(&tampered_file, &tampered).unwrap();
    assert!(restore_node_backup(&tampered_file, &target, &overwrite_opts).is_err());
    assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"UNTOUCHED");

    let truncated_file = dir.path().join("truncated.idb2");
    let full = fs::read(&archive).unwrap();
    fs::write(&truncated_file, &full[..full.len() - 16]).unwrap();
    assert!(restore_node_backup(&truncated_file, &target, &overwrite_opts).is_err());
    assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"UNTOUCHED");

    let mut trav_buf = Vec::new();
    let mut w = IdBundleV2Writer::new(&mut trav_buf).unwrap();
    assert!(matches!(
        w.add_entry("../../evil", "text/plain", 4, Cursor::new(b"evil")),
        Err(IdBundleError::UnsafeEntryName(_))
    ));

    // Clean atomic restore into fresh destination + content parity + real redb compaction!
    let restored = dir.path().join("restored-node");
    let res = restore_node_backup(&archive, &restored, &NodeRestoreOptions::default()).unwrap();
    assert_eq!(res.stores_verified, 2);

    let restored_gp =
        GamePersistenceStore::open(restored.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let (_, bytes) = restored_gp.latest_autosave("perm-1").unwrap().unwrap();
    assert_eq!(bytes, b"hall-of-fame-state");
    drop(restored_gp);

    let compact_rep = compact_node_redb_stores(&restored).unwrap();
    assert!(compact_rep.total_reclaimed_bytes > 0);
    assert!(compact_rep.total_after_bytes < compact_rep.total_before_bytes);
}

/// Scenario 5 (under `--features web`): Live Axum HTTP instance/policy/autosave(409)/replay/backup
/// round-trip + `HostedBackupSyncClient` push/pull + `HostedGraphSyncCoordinator` custody
/// + cold restart persistence.
#[cfg(feature = "web")]
#[tokio::test]
async fn scenario5_live_axum_http_roundtrip_hosted_sync_push_pull_and_cold_restart() {
    use std::net::SocketAddr;
    use std::sync::Arc;

    use id_sync::hosted_graph_sync::HostedGraphSyncCoordinator;
    use id_web::default_home::DefaultHomeState;
    use id_web::{AppState, WebSecurity, create_router};
    use iroh_blobs::store::mem::MemStore;
    use serde_json::json;

    async fn spawn_server(dir: &std::path::Path) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let store: iroh_blobs::api::Store = MemStore::new().into();
        let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
        let docs = iroh_docs::protocol::Docs::memory()
            .spawn(endpoint, store.clone(), gossip)
            .await
            .unwrap();
        let tag_store = Arc::new(
            id_store::tags::TagStore::init_in(&docs, "m2-e2e-web", dir.join("meta"))
                .await
                .unwrap(),
        );
        let mut state = AppState::new(
            store,
            None,
            "m2-e2e-node".to_owned(),
            tag_store,
            [31_u8; 32],
            dir.join("identities.redb"),
        )
        .await
        .unwrap();
        state.default_home = Arc::new(
            DefaultHomeState::open(dir.join("default-home.redb"), None)
                .await
                .unwrap(),
        );
        let router = create_router(state, WebSecurity::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (addr, handle)
    }

    // Verify cleartext non-loopback HTTP rejection even with web feature on.
    assert!(HostedBackupSyncClient::new("http://remote-hosted.example:8080", None).is_err());

    let dir = tempfile::tempdir().unwrap();
    let http = reqwest::Client::builder().no_proxy().build().unwrap();

    // --- Boot 1 ---
    let (addr1, handle1) = spawn_server(dir.path()).await;
    let base1 = format!("http://{addr1}");

    let r = http
        .post(format!("{base1}/api/instances"))
        .json(&json!({
            "instance_id": "live-chess-1",
            "app_id": "chess",
            "world_id": "world-live",
            "policy": "autosaved",
            "write_lease_epoch": 2
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 201);

    let r = http
        .post(format!("{base1}/api/instances/live-chess-1/autosave"))
        .json(&json!({
            "seq": 1,
            "tick": 10,
            "write_lease_epoch": 2,
            "state": "state-v1",
            "milestone": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);

    // 409 Conflict on stale epoch & stale seq!
    let r_stale_ep = http
        .post(format!("{base1}/api/instances/live-chess-1/autosave"))
        .json(&json!({
            "seq": 2,
            "tick": 20,
            "write_lease_epoch": 1,
            "state": "stale-epoch"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_stale_ep.status().as_u16(), 409);

    let r_stale_seq = http
        .post(format!("{base1}/api/instances/live-chess-1/autosave"))
        .json(&json!({
            "seq": 1,
            "tick": 20,
            "write_lease_epoch": 2,
            "state": "stale-seq"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_stale_seq.status().as_u16(), 409);

    let r_promote = http
        .post(format!("{base1}/api/instances/live-chess-1/policy"))
        .json(&json!({
            "policy": "pinned_permanent",
            "reason": "e2e-championship"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_promote.status().as_u16(), 200);

    let r_frame = http
        .post(format!("{base1}/api/instances/live-chess-1/replay/frame"))
        .json(&json!({
            "seq": 0,
            "tick": 1,
            "actor": "alice",
            "action": {"move": "d2d4"},
            "keyframe_state": "board-after-d4",
            "seal_segment": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_frame.status().as_u16(), 200);

    // Push a local node backup archive via HostedBackupSyncClient -> live Axum `/api/backup/verify?store=1`
    // and track custody via M1 HostedGraphSyncCoordinator!
    let local_node = dir.path().join("local-lan-node");
    fs::create_dir_all(&local_node).unwrap();
    let local_gp =
        GamePersistenceStore::open(local_node.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    local_gp
        .create_instance(
            "lan-chess",
            "chess",
            "world-lan",
            InstancePersistencePolicy::default_autosaved(),
            1,
            100,
        )
        .unwrap();
    local_gp
        .put_autosave("lan-chess", 1, 1, 1, b"lan-state", true, 200, Some(1))
        .unwrap();
    drop(local_gp);

    let local_archive = dir.path().join("lan-backup.idb2");
    let mut bkp_opts = NodeBackupOptions::new("lan-node", 1_700_000_000_001);
    bkp_opts.backup_id = Some("lan-bkp-01".into());
    create_node_backup(&local_node, &local_archive, &bkp_opts).unwrap();

    let sync_client = HostedBackupSyncClient::new(&base1, None).unwrap();
    let mut coord = HostedGraphSyncCoordinator::new("m2-binding", &base1);
    let pushed = sync_client
        .push_backup(
            &local_archive,
            Some(&mut coord),
            Some(9_999_999_999_999),
            5_000,
        )
        .await
        .unwrap();
    assert_eq!(pushed.backup_id, "lan-bkp-01");
    assert_eq!(pushed.custody.unwrap().wire_state(), "retained-until");

    // Pull it back via HostedBackupSyncClient -> live Axum `/api/backup/lan-bkp-01/download`!
    let pulled_path = dir.path().join("pulled.idb2");
    let pulled = sync_client
        .pull_backup("lan-bkp-01", &pulled_path, Some(&pushed.archive_blake3))
        .await
        .unwrap();
    assert_eq!(pulled.verification.archive_blake3, pushed.archive_blake3);

    handle1.abort();
    let _ = handle1.await;

    // --- Boot 2: Cold restart verifies durable persistence of instances, autosaves, replays, and backups ---
    let (addr2, handle2) = spawn_server(dir.path()).await;
    let base2 = format!("http://{addr2}");

    let latest: serde_json::Value = http
        .get(format!(
            "{base2}/api/instances/live-chess-1/autosave/latest"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(latest["checkpoint"]["seq"], 1);
    assert_eq!(latest["state_utf8"], "state-v1");

    let verify: serde_json::Value = http
        .get(format!("{base2}/api/instances/live-chess-1/replay/verify"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(verify["valid"], true);
    assert_eq!(verify["frame_count"], 1);

    let list: serde_json::Value = http
        .get(format!("{base2}/api/backup/list"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list["count"], 1);
    assert_eq!(list["backups"][0]["backup_id"], "lan-bkp-01");

    handle2.abort();
    let _ = handle2.await;
}
