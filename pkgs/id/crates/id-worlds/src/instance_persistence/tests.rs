#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::lease_policy::{LeasePolicyError, OwnershipScope};
use id_core::game_persistence::{InstancePersistencePolicy, ReplayHeader};
use id_store::instance_persistence::GamePersistenceStore;
use id_store::session_replay::replay_session;

use crate::instance_pool::{DrainCheckpointHook, InstancePersistenceClass};

use super::*;

#[test]
fn ownership_scope_bridge_enforces_local_owner_non_expiring_invariant() {
    let eph = InstancePersistencePolicy::default_ephemeral();
    assert_eq!(
        policy_durability_ownership_scope(&eph),
        OwnershipScope::WorldSession
    );
    assert_policy_ownership_invariant(&eph).unwrap();

    let auto = InstancePersistencePolicy::default_autosaved();
    assert_eq!(
        policy_durability_ownership_scope(&auto),
        OwnershipScope::LocalOwner
    );
    assert_eq!(
        OwnershipScope::LocalOwner.require_lease_domain(),
        Err(LeasePolicyError::LocalOwnershipCannotExpire {
            scope: OwnershipScope::LocalOwner
        })
    );
    assert_policy_ownership_invariant(&auto).unwrap();

    let perm = InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "tournament-final".into(),
        pinned_by: [4_u8; 32],
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    };
    assert_eq!(
        policy_durability_ownership_scope(&perm),
        OwnershipScope::LocalOwner
    );
    assert_policy_ownership_invariant(&perm).unwrap();

    let pool_class = policy_to_pool_class(&perm, "inst-chess-9");
    assert!(pool_class.is_pinned_permanent());
    let roundtrip = pool_class_to_default_policy(&pool_class, [4_u8; 32]);
    assert!(roundtrip.is_pinned_permanent());

    let auto_class = InstancePersistenceClass::AutoSaved {
        checkpoint_interval_secs: 45,
    };
    let auto_policy = pool_class_to_default_policy(&auto_class, [1_u8; 32]);
    assert_policy_ownership_invariant(&auto_policy).unwrap();
}

#[test]
fn autosave_scheduler_debounces_fences_and_handles_m1_drain_hook() {
    let store = GamePersistenceStore::in_memory().unwrap();
    let policy = InstancePersistencePolicy::AutoSaved {
        autosave_every_ticks: 10,
        autosave_interval_ms: 5_000,
        keep_latest_checkpoints: 3,
        keep_replay: true,
        backup_to_hosted: true,
        retention_grace_ms: 1_000,
    };
    store
        .create_instance("inst-1", "chess", "world-1", policy, 2, 100)
        .unwrap();

    let mut sched = AutoSaveScheduler::new();
    // Initial save is immediately due.
    let first = sched
        .maybe_autosave(&store, "inst-1", 1, 1, 2, b"s1", false, 1_000)
        .unwrap();
    assert!(first.is_some());

    // Debounced: tick delta < 10 AND time delta < 5_000 -> skipped.
    let skipped = sched
        .maybe_autosave(&store, "inst-1", 5, 1, 2, b"s2", false, 3_000)
        .unwrap();
    assert!(skipped.is_none());

    // Triggered by tick cadence (>= 10 ticks).
    let by_tick = sched
        .maybe_autosave(&store, "inst-1", 12, 1, 2, b"s3", false, 3_500)
        .unwrap();
    assert!(by_tick.is_some());

    // Stale write epoch rejected fail-closed.
    let stale = sched.maybe_autosave(&store, "inst-1", 25, 1, 1, b"stale", false, 9_000);
    assert!(matches!(
        stale,
        Err(WorldPersistenceError::Contract(
            GamePersistenceError::StaleWriteEpoch {
                presented: 1,
                active: 2
            }
        ))
    ));

    // M1 DrainCheckpointHook forces a milestone checkpoint even before debounce window.
    let hook = DrainCheckpointHook {
        world_name: "world-1".into(),
        instance_id: "inst-1".into(),
        last_sequence: 14,
        graph_head: [0xaa_u8; 32],
    };
    let final_cp = sched
        .handle_drain_checkpoint_hook(&store, &hook, 1, 3, b"drain-final", 4_000)
        .unwrap();
    assert!(final_cp.milestone);
    assert_eq!(final_cp.write_lease_epoch, 3);
    assert_eq!(final_cp.tick, 14);
}

#[test]
fn replay_recorder_emits_keyframes_seals_segments_and_replays_cleanly() {
    let store = GamePersistenceStore::in_memory().unwrap();
    store
        .create_instance(
            "rec-1",
            "checkers",
            "world-chk",
            InstancePersistencePolicy::default_autosaved(),
            1,
            500,
        )
        .unwrap();
    let init = b"initial-checkers-board";
    let header = ReplayHeader {
        instance_id: "rec-1".into(),
        app_id: "checkers".into(),
        app_version: "1.0.0".into(),
        world_id: "world-chk".into(),
        initial_seed: 7,
        initial_state_blake3: *blake3::hash(init).as_bytes(),
        players: vec!["p1".into(), "p2".into()],
        started_at_mono_ms: 1_000,
        keyframe_interval: 2,
    };

    let mut recorder = ReplayRecorder::start(&store, &header, init, 3).unwrap();
    let mut sealed_count = 0_usize;
    for seq in 0..5_u64 {
        let state = format!("checkers-state-{seq}").into_bytes();
        let (frame, maybe_seg) = recorder
            .record_action(
                &store,
                (seq + 1) * 2,
                1_000 + seq * 100,
                "p1",
                format!(r#"{{"step":{seq}}}"#),
                &state,
                false,
            )
            .unwrap();
        assert_eq!(frame.seq, seq);
        assert_eq!(frame.keyframe_blob_id.is_some(), seq % 2 == 0);
        if maybe_seg.is_some() {
            sealed_count += 1;
        }
    }
    assert_eq!(sealed_count, 1);
    let tail = recorder
        .flush_segment(&store, Some(b"final-audit"))
        .unwrap();
    assert!(tail.is_some());

    let verified = store.verify_replay("rec-1").unwrap();
    assert_eq!(verified.frame_count, 5);
    assert_eq!(verified.segment_count, 2);
    assert_eq!(verified.keyframe_count, 3);

    let owner = p2panda_core::SigningKey::from_bytes(&[19_u8; 32]);
    let events = store
        .export_session_checkpoint_events("rec-1", &owner)
        .unwrap();
    let session = replay_session(events).unwrap();
    assert_eq!(session.frames, 5);
    assert_eq!(session.segments, 2);
}

#[test]
fn hosted_backup_client_strictly_rejects_non_loopback_cleartext_http() {
    for ok_url in [
        "https://backup.example.org",
        "https://backup.example.org:8443/prefix/",
        "http://localhost:8080",
        "http://127.0.0.1:9000",
        "http://[::1]:9000",
    ] {
        assert!(
            HostedBackupSyncClient::new(ok_url, None).is_ok(),
            "expected valid URL: {ok_url}"
        );
    }

    for bad_url in [
        "http://backup.example.org",
        "http://192.168.1.25:8080",
        "http://10.0.0.5:8080",
        "http://[2001:db8::1]:8080",
        "ftp://backup.example.org",
        "https://user:pass@backup.example.org",
        "http://localhost:8080?x=1",
        "https://backup.example.org#frag",
        r"https://backup.example.org\evil",
        "",
    ] {
        let res = HostedBackupSyncClient::new(bad_url, None);
        assert!(
            matches!(res, Err(WorldPersistenceError::InvalidHostedUrl { .. })),
            "expected fail-closed rejection for: {bad_url}"
        );
    }

    for bad_id in ["", ".", "..", ".hidden", "trail.", "a..b", "a/b", r"a\b"] {
        assert!(
            matches!(
                validate_backup_id(bad_id),
                Err(WorldPersistenceError::InvalidBackupId(_))
            ),
            "expected backup_id rejection for: {bad_id:?}"
        );
    }
    assert!(validate_backup_id("bkp-2026_01.idb2").is_ok());
}

#[tokio::test]
async fn hosted_backup_client_blocks_redirects_and_caps_streaming_downloads() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;

    // 1. Server returning 302 redirect to cleartext non-loopback IP -> MUST NOT follow redirect!
    let redirect_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let redirect_addr = redirect_listener.local_addr().unwrap();
    let redirect_task = tokio::spawn(async move {
        let (mut sock, _) = redirect_listener.accept().await.unwrap();
        let mut req_buf = [0_u8; 1024];
        let _ = sock.read(&mut req_buf).await;
        let _ = sock
            .write_all(
                b"HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1/evil\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await;
    });

    let dir = tempfile::tempdir().unwrap();
    let out_redirect = dir.path().join("redirect.idb2");
    let client = HostedBackupSyncClient::new(&format!("http://{redirect_addr}"), None).unwrap();
    let err = client
        .pull_backup("bkp-1", &out_redirect, None)
        .await
        .unwrap_err();
    assert!(matches!(err, WorldPersistenceError::Http(msg) if msg.contains("302")));
    assert!(!out_redirect.exists());
    redirect_task.await.unwrap();

    // 2. Chunked stream (no Content-Length) exceeding max_archive_bytes -> fails closed with
    //    ArchiveTooLarge and cleans up any sibling .pull-backup-*.tmp file!
    let stream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stream_addr = stream_listener.local_addr().unwrap();
    let stream_task = tokio::spawn(async move {
        let (mut sock, _) = stream_listener.accept().await.unwrap();
        let mut req_buf = [0_u8; 1024];
        let _ = sock.read(&mut req_buf).await;
        let _ = sock
            .write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
            )
            .await;
        let chunk_payload = vec![b'A'; 512];
        for _ in 0..8 {
            if sock.write_all(b"200\r\n").await.is_err()
                || sock.write_all(&chunk_payload).await.is_err()
                || sock.write_all(b"\r\n").await.is_err()
            {
                break;
            }
        }
        let _ = sock.write_all(b"0\r\n\r\n").await;
    });

    let out_dir = dir.path().join("pull-cap");
    let out_big = out_dir.join("too-big.idb2");
    let capped_client = HostedBackupSyncClient::new(&format!("http://{stream_addr}"), None)
        .unwrap()
        .with_max_archive_bytes(1024);
    let cap_err = capped_client
        .pull_backup("bkp-big", &out_big, None)
        .await
        .unwrap_err();
    assert!(matches!(
        cap_err,
        WorldPersistenceError::Backup(NodeBackupError::ArchiveTooLarge { limit: 1024, .. })
    ));
    assert!(!out_big.exists());
    let leftover_tmps: Vec<_> = fs::read_dir(&out_dir)
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(leftover_tmps.is_empty(), "expected 0 leftover temp files");
    let _ = stream_task.await;
}
