#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::game_persistence::{
    GamePersistenceError, InstancePersistencePolicy, PolicyTransitionKind, ReplayFrame,
    ReplayHeader,
};
use id_core::jini_lease::LeaseError;
use id_core::signed_envelope::LogicalGraphId;

use crate::blob_object_store::{BlobObjectStore, BlobObjectStoreError};
use crate::graph_gc::{BlobGcBarrierError, PartitionGcBarrier, PeerReplicaId, PinHoldReason};
use crate::session_replay::replay_session;

use super::*;

fn test_coordinator(
    dir: &std::path::Path,
    grace_ms: u64,
    peers: Vec<PeerReplicaId>,
) -> InstanceLifecycleCoordinator {
    let store = GamePersistenceStore::open(dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let blob_store = BlobObjectStore::open(dir.join("blobs.redb")).unwrap();
    let barrier = PartitionGcBarrier::new(grace_ms, peers);
    let signer = SigningKey::from_bytes(&[7_u8; 32]);
    let graph_id = LogicalGraphId::new([3_u8; 32]);
    InstanceLifecycleCoordinator::new(store, blob_store, barrier, signer, "test-node", graph_id)
}

#[test]
fn ephemeral_lifecycle_requires_expiry_grace_and_peer_ack_while_permanent_is_gc_immune() {
    let dir = tempfile::tempdir().unwrap();
    let peer_a = PeerReplicaId::new("replica-peer-a").unwrap();
    let mut coord = test_coordinator(dir.path(), 5_000, vec![peer_a.clone()]);

    let eph_policy = InstancePersistencePolicy::Ephemeral {
        session_lease_ttl_ms: 10_000,
        grace_after_close_ms: 5_000,
    };
    coord
        .register_instance("inst-eph", "tic-tac-toe", "world-1", eph_policy, 1, 1_000)
        .unwrap();

    let perm_policy = InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "championship-final".into(),
        pinned_by: [9_u8; 32],
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    };
    coord
        .register_instance("inst-perm", "chess", "world-2", perm_policy, 1, 1_000)
        .unwrap();

    coord
        .record_autosave(
            "inst-eph",
            1,
            1,
            1,
            b"ephemeral-board-state",
            false,
            2_000,
            Some(1),
            1,
        )
        .unwrap();
    coord
        .record_autosave(
            "inst-perm",
            1,
            1,
            1,
            b"permanent-match-state-1",
            false,
            2_000,
            Some(1),
            1,
        )
        .unwrap();
    coord
        .record_autosave(
            "inst-perm",
            2,
            1,
            1,
            b"permanent-match-state-2",
            false,
            3_000,
            Some(2),
            1,
        )
        .unwrap();

    // `id/succeeds` lineage edge recorded between permanent checkpoints.
    assert_eq!(coord.blob_store().succeeds_edges().unwrap().len(), 1);

    // PinnedPermanent cannot be expired via ephemeral expiry.
    assert!(matches!(
        coord.expire_ephemeral_instance("inst-perm", 50_000, 1, true),
        Err(CoordinatorError::CannotExpireInstance { .. })
    ));

    // Ephemeral cannot be expired before lease deadline when force_close = false.
    assert!(matches!(
        coord.expire_ephemeral_instance("inst-eph", 10_999, 1, false),
        Err(CoordinatorError::CannotExpireInstance { .. })
    ));

    // Expire ephemeral instance at 11_000 (past 1_000 + 10_000 deadline).
    let tombstoned = coord
        .expire_ephemeral_instance("inst-eph", 11_000, 1, false)
        .unwrap();
    assert_eq!(tombstoned, 1);

    // Before grace window elapses (11_000 + 5_000 = 16_000), GC collects NOTHING.
    let sweep_grace = coord.run_gc_sweep(15_999).unwrap();
    assert_eq!(sweep_grace.objects_collected, 0);

    // After grace window elapses, STILL blocked because `peer_a` has not acked epoch 1!
    let sweep_unacked = coord.run_gc_sweep(20_000).unwrap();
    assert_eq!(sweep_unacked.objects_collected, 0);

    // Once `peer_a` acks epoch 1, ONLY the ephemeral blob is collected; permanent blobs remain 100% immune!
    coord.record_peer_frontier_ack(&peer_a, 1).unwrap();
    let sweep_done = coord.run_gc_sweep(20_000).unwrap();
    assert_eq!(sweep_done.objects_collected, 1);
    assert_eq!(sweep_done.retained.len(), 2);

    let perm_blobs = coord.tracked_blobs("inst-perm").to_vec();
    assert_eq!(perm_blobs.len(), 2);
    for b in perm_blobs {
        assert!(coord.blob_store().has_object(&b.envelope_id).unwrap());
        assert!(coord.blob_store().has_payload(&b.content_id).unwrap());

        // Verify all three PinnedPermanent durability holds:
        // 1. Barrier live reference (`add_live_reference`) + tombstone refusal.
        let retained = sweep_done
            .retained
            .iter()
            .find(|entry| entry.blob_id == b.blob_id)
            .expect("permanent blob must appear in sweep retained entries");
        assert!(
            retained
                .reasons
                .contains(&PinHoldReason::LiveGraphReference)
        );
        assert!(retained.reasons.contains(&PinHoldReason::ExplicitPin));
        assert_eq!(
            coord.barrier_mut().tombstone_blob(b.blob_id, 20_000, 1),
            Err(BlobGcBarrierError::BlobStillReferenced(b.blob_id))
        );

        // 2. Barrier explicit pin (`add_explicit_pin`), evaluated independently of storage pins.
        let expected_explicit_pin = b
            .explicit_pin_label
            .as_deref()
            .expect("permanent blob must record explicit_pin_label");
        let barrier_pins = coord
            .barrier()
            .evaluate_pins_for_blob(b.blob_id, &[], 20_000);
        assert!(barrier_pins.iter().any(|pin| {
            pin.reason == PinHoldReason::ExplicitPin && pin.holder == expected_explicit_pin
        }));

        // 3. Storage-layer content pin (`blob_store.pin_content`) + fail-closed delete refusal.
        let expected_storage_pin = b
            .storage_pin_label
            .as_deref()
            .expect("permanent blob must record storage_pin_label");
        let store_pins = coord
            .blob_store()
            .list_pins_for_content(&b.content_id)
            .unwrap();
        assert!(
            store_pins
                .iter()
                .any(|reason| reason == expected_storage_pin)
        );
        assert!(matches!(
            coord.blob_store().delete_unpinned_blob(&b.envelope_id),
            Err(BlobObjectStoreError::BlobPinned {
                envelope_id,
                content_id,
                ..
            }) if envelope_id == b.envelope_id && content_id == b.content_id
        ));
    }
}

#[test]
fn promotion_resurrects_tombstoned_blobs_and_audited_demotion_allows_reclaim() {
    let dir = tempfile::tempdir().unwrap();
    let mut coord = test_coordinator(dir.path(), 1_000, Vec::new());

    coord
        .register_instance(
            "inst-rising",
            "roguelike",
            "world-rogue",
            InstancePersistencePolicy::Ephemeral {
                session_lease_ttl_ms: 5_000,
                grace_after_close_ms: 1_000,
            },
            1,
            1_000,
        )
        .unwrap();
    coord
        .record_autosave(
            "inst-rising",
            10,
            1,
            1,
            b"legendary-run-save",
            false,
            2_000,
            Some(1),
            1,
        )
        .unwrap();

    // Tombstone ephemeral blob on close.
    coord
        .expire_ephemeral_instance("inst-rising", 7_000, 1, false)
        .unwrap();
    let blob_id = coord.tracked_blobs("inst-rising")[0].blob_id;
    assert!(coord.barrier().tombstone_of(&blob_id).is_some());

    // Promote to PinnedPermanent BEFORE GC runs -> resurrects tombstone cleanly!
    let (updated, trans) = coord
        .promote_to_permanent(
            "inst-rising",
            "amazing-boss-kill",
            [5_u8; 32],
            true,
            true,
            true,
            7_500,
        )
        .unwrap();
    assert!(updated.policy.is_pinned_permanent());
    assert_eq!(trans.kind, PolicyTransitionKind::Promote);
    assert!(coord.barrier().tombstone_of(&blob_id).is_none());

    // Even far in the future, GC sweep collects NOTHING.
    let sweep = coord.run_gc_sweep(999_999).unwrap();
    assert_eq!(sweep.objects_collected, 0);

    // Explicit audited demotion to Ephemeral + expire allows subsequent GC reclaim.
    let (_, demote_rec) = coord
        .demote_policy(
            "inst-rising",
            &InstancePersistencePolicy::Ephemeral {
                session_lease_ttl_ms: 1_000,
                grace_after_close_ms: 1_000,
            },
            "operator unpinned archived run",
            [5_u8; 32],
            1_000_000,
            2,
        )
        .unwrap();
    assert_eq!(demote_rec.kind, PolicyTransitionKind::AuditedDemote);
    assert_eq!(
        coord.store().policy_history("inst-rising").unwrap().len(),
        2
    );

    coord
        .expire_ephemeral_instance("inst-rising", 1_002_000, 2, false)
        .unwrap();
    let sweep_reclaimed = coord.run_gc_sweep(1_005_000).unwrap();
    assert_eq!(sweep_reclaimed.objects_collected, 1);
}

#[test]
fn autosave_crash_recovery_fencing_and_rolling_pruning() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join(DEFAULT_GAME_PERSISTENCE_FILE_NAME);
    {
        let mut coord = test_coordinator(dir.path(), 500, Vec::new());
        let policy = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 10,
            autosave_interval_ms: 1_000,
            keep_latest_checkpoints: 2,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 500,
        };
        coord
            .register_instance("inst-auto", "colony", "world-col", policy, 2, 100)
            .unwrap();

        // Save 1 (regular), 2 (milestone), 3 (regular), 4 (regular) -> seq 1 pruned, milestone 2 kept, 3 & 4 kept!
        let r1 = coord
            .record_autosave("inst-auto", 10, 1, 2, b"state-1", false, 1_000, Some(1), 1)
            .unwrap();
        assert_eq!(r1.pruned_checkpoints.len(), 0);
        let _r2 = coord
            .record_autosave(
                "inst-auto",
                20,
                1,
                2,
                b"state-2-milestone",
                true,
                2_000,
                Some(2),
                1,
            )
            .unwrap();
        let _r3 = coord
            .record_autosave("inst-auto", 30, 1, 2, b"state-3", false, 3_000, Some(3), 1)
            .unwrap();
        let r4 = coord
            .record_autosave("inst-auto", 40, 1, 3, b"state-4", false, 4_000, Some(4), 2)
            .unwrap();
        assert_eq!(r4.pruned_checkpoints.len(), 1);
        assert_eq!(r4.pruned_checkpoints[0].seq, 1);
        assert_eq!(r4.retained_count, 3); // seq 2 (milestone), 3, 4

        // Stale write_lease_epoch rejected fail-closed with ZERO mutation!
        let stale_ep = coord.record_autosave(
            "inst-auto",
            50,
            1,
            2,
            b"stale-writer-state",
            false,
            5_000,
            Some(5),
            2,
        );
        assert!(matches!(
            stale_ep,
            Err(CoordinatorError::Lease(LeaseError::StaleEpoch {
                presented: 2,
                active: 3
            }))
        ));

        // Stale seq rejected fail-closed with ZERO mutation!
        let stale_seq = coord.record_autosave(
            "inst-auto",
            50,
            1,
            3,
            b"stale-seq-state",
            false,
            5_000,
            Some(4),
            2,
        );
        assert!(matches!(
            stale_seq,
            Err(CoordinatorError::Store(
                GamePersistenceStoreError::Contract(GamePersistenceError::StaleCheckpointSeq {
                    presented: 4,
                    latest: 4
                })
            ))
        ));

        // Superseded seq 1 blob can be reclaimed after grace; seq 2, 3, 4 stay retained.
        let sweep = coord.run_gc_sweep(5_000).unwrap();
        assert_eq!(sweep.objects_collected, 1);
        assert_eq!(sweep.retained.len(), 3);
    }

    // Reopen .game-persistence.redb cold to verify crash recovery.
    let reopened = GamePersistenceStore::open(&db_path).unwrap();
    let (latest_cp, latest_bytes) = reopened.latest_autosave("inst-auto").unwrap().unwrap();
    assert_eq!(latest_cp.seq, 4);
    assert_eq!(latest_cp.write_lease_epoch, 3);
    assert_eq!(latest_bytes, b"state-4");
    let seqs: Vec<u64> = reopened
        .list_autosaves("inst-auto")
        .unwrap()
        .into_iter()
        .map(|c| c.seq)
        .collect();
    assert_eq!(seqs, vec![2, 3, 4]);
}

#[test]
fn replay_storage_verifies_seeks_and_exports_session_replay_checkpoint_chain() {
    let store = GamePersistenceStore::in_memory().unwrap();
    store
        .create_instance(
            "match-77",
            "chess",
            "world-77",
            InstancePersistencePolicy::default_autosaved(),
            1,
            1_000,
        )
        .unwrap();

    let init_state = b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
    let header = ReplayHeader {
        instance_id: "match-77".into(),
        app_id: "chess".into(),
        app_version: "2.0.0".into(),
        world_id: "world-77".into(),
        initial_seed: 12345,
        initial_state_blake3: *blake3::hash(init_state).as_bytes(),
        players: vec!["alice".into(), "bob".into()],
        started_at_mono_ms: 1_000,
        keyframe_interval: 2,
    };
    store.init_replay(&header, Some(init_state)).unwrap();

    for seq in 0..6_u64 {
        let state = format!("fen-after-move-{seq}").into_bytes();
        let digest = *blake3::hash(&state).as_bytes();
        let is_kf = seq % 2 == 0;
        let frame = ReplayFrame {
            seq,
            tick: (seq + 1) * 5,
            recorded_at_mono_ms: 1_000 + seq * 250,
            actor_id: if seq % 2 == 0 {
                "alice".into()
            } else {
                "bob".into()
            },
            action_json: format!(r#"{{"ply":{seq}}}"#),
            post_state_blake3: digest,
            keyframe_blob_id: is_kf.then_some(digest),
        };
        store
            .append_replay_frame("match-77", frame, is_kf.then_some(state.as_slice()))
            .unwrap();
        if seq == 2 || seq == 5 {
            let audit = format!("audit-segment-{seq}").into_bytes();
            store.seal_replay_segment("match-77", Some(&audit)).unwrap();
        }
    }

    let report = store.verify_replay("match-77").unwrap();
    assert_eq!(report.frame_count, 6);
    assert_eq!(report.segment_count, 2);
    assert_eq!(report.keyframe_count, 3);

    // Off-boundary seek to seq 5 -> nearest preceding keyframe is seq 4 + tail [5].
    let seek = store.seek_replay_by_seq("match-77", 5).unwrap();
    assert_eq!(seek.base_keyframe_seq, Some(4));
    assert_eq!(seek.tail_frames.len(), 1);
    assert_eq!(seek.tail_frames[0].seq, 5);

    // Export CheckpointEvent chain and verify directly with `session_replay::replay_session`!
    let p2_owner = p2panda_core::SigningKey::from_bytes(&[11_u8; 32]);
    let events = store
        .export_session_checkpoint_events("match-77", &p2_owner)
        .unwrap();
    assert_eq!(events.len(), 2);
    // Shuffle to prove order-independent chain verification.
    let replayed = replay_session(vec![events[1].clone(), events[0].clone()]).unwrap();
    assert_eq!(replayed.segments, 2);
    assert_eq!(replayed.frames, 6);
    assert_eq!(replayed.audit_blobs.len(), 2);

    // Snapshot export -> import round-trip preserves everything identically.
    let snap = store.export_snapshot().unwrap();
    let store2 = GamePersistenceStore::in_memory().unwrap();
    store2.import_snapshot(&snap).unwrap();
    assert_eq!(store2.verify_replay("match-77").unwrap(), report);
}

#[test]
fn autosaved_promote_demote_ephemeral_expire_gc_leaves_zero_leaked_pins() {
    let dir = tempfile::tempdir().unwrap();
    let mut coord = test_coordinator(dir.path(), 1_000, Vec::new());

    coord
        .register_instance(
            "inst-cycle",
            "chess",
            "world-cycle",
            InstancePersistencePolicy::default_autosaved(),
            1,
            1_000,
        )
        .unwrap();
    coord
        .record_autosave(
            "inst-cycle",
            1,
            1,
            1,
            b"autosaved-state",
            false,
            2_000,
            Some(1),
            1,
        )
        .unwrap();
    coord
        .promote_to_permanent(
            "inst-cycle",
            "great-run",
            [4_u8; 32],
            true,
            true,
            true,
            3_000,
        )
        .unwrap();
    coord
        .demote_policy(
            "inst-cycle",
            &InstancePersistencePolicy::Ephemeral {
                session_lease_ttl_ms: 1_000,
                grace_after_close_ms: 1_000,
            },
            "operator archived and unpinned",
            [4_u8; 32],
            4_000,
            2,
        )
        .unwrap();

    // Must NOT fail with BlobStillReferenced (old autosave live-ref & storage pin were removed!).
    let tombstoned = coord
        .expire_ephemeral_instance("inst-cycle", 6_000, 2, false)
        .unwrap();
    assert_eq!(tombstoned, 1);

    let sweep = coord.run_gc_sweep(8_000).unwrap();
    assert_eq!(sweep.objects_collected, 1);
    assert_eq!(coord.tracked_blobs("inst-cycle"), []);
}

#[test]
fn zero_blob_policy_transitions_update_ephemeral_windows_accurately() {
    let dir = tempfile::tempdir().unwrap();
    let mut coord = test_coordinator(dir.path(), 1_000, Vec::new());

    // Register 0-blob AutoSaved instance -> demote to Ephemeral MUST install a LocalLeaseWindow.
    coord
        .register_instance(
            "inst-zero",
            "chess",
            "world-zero",
            InstancePersistencePolicy::default_autosaved(),
            1,
            1_000,
        )
        .unwrap();
    assert!(coord.ephemeral_window("inst-zero").is_none());

    coord
        .demote_policy(
            "inst-zero",
            &InstancePersistencePolicy::Ephemeral {
                session_lease_ttl_ms: 5_000,
                grace_after_close_ms: 1_000,
            },
            "demote unused instance",
            [2_u8; 32],
            2_000,
            1,
        )
        .unwrap();
    let window = coord
        .ephemeral_window("inst-zero")
        .expect("0-blob demote to Ephemeral must install lease window");
    assert_eq!(window.deadline_mono_ms, 7_000);
    // Cannot expire before deadline when force_close = false.
    assert!(matches!(
        coord.expire_ephemeral_instance("inst-zero", 6_999, 1, false),
        Err(CoordinatorError::CannotExpireInstance { .. })
    ));

    // Transitioning 0-blob Ephemeral -> AutoSaved via demote_policy MUST clear stale lease window.
    coord
        .demote_policy(
            "inst-zero",
            &InstancePersistencePolicy::default_autosaved(),
            "upgrade to autosaved",
            [2_u8; 32],
            3_000,
            1,
        )
        .unwrap();
    assert!(coord.ephemeral_window("inst-zero").is_none());
}

#[test]
fn pruned_and_collected_blobs_are_not_resurrected_on_promote() {
    let dir = tempfile::tempdir().unwrap();
    let mut coord = test_coordinator(dir.path(), 500, Vec::new());
    let policy = InstancePersistencePolicy::AutoSaved {
        autosave_every_ticks: 1,
        autosave_interval_ms: 100,
        keep_latest_checkpoints: 1,
        keep_replay: true,
        backup_to_hosted: false,
        retention_grace_ms: 500,
    };
    coord
        .register_instance("inst-prune", "colony", "world-p", policy, 1, 100)
        .unwrap();
    coord
        .record_autosave(
            "inst-prune",
            1,
            1,
            1,
            b"cp-1-pruned",
            false,
            1_000,
            Some(1),
            1,
        )
        .unwrap();
    let cp1_blob = coord.tracked_blobs("inst-prune")[0].blob_id;
    let r2 = coord
        .record_autosave(
            "inst-prune",
            2,
            1,
            1,
            b"cp-2-kept",
            false,
            2_000,
            Some(2),
            1,
        )
        .unwrap();
    assert_eq!(r2.pruned_checkpoints.len(), 1);

    // Promote BEFORE GC sweep -> pruned cp1 MUST remain retired/tombstoned and NOT be re-pinned!
    coord
        .promote_to_permanent(
            "inst-prune",
            "keep-final",
            [7_u8; 32],
            true,
            true,
            true,
            2_100,
        )
        .unwrap();
    assert!(coord.barrier().tombstone_of(&cp1_blob).is_some());

    // After grace window, GC collects ONLY pruned cp1 and removes it from tracked_blobs!
    let sweep = coord.run_gc_sweep(3_000).unwrap();
    assert_eq!(sweep.objects_collected, 1);
    assert_eq!(coord.tracked_blobs("inst-prune").len(), 1);
    assert_eq!(
        coord.tracked_blobs("inst-prune")[0].kind,
        TrackedBlobKind::Autosave {
            seq: 2,
            milestone: false
        }
    );
}

#[test]
fn put_autosave_rejects_empty_and_oversized_payloads_without_mutating_state() {
    let store = GamePersistenceStore::in_memory().unwrap();
    store
        .create_instance(
            "inst-bounds",
            "chess",
            "world-b",
            InstancePersistencePolicy::default_autosaved(),
            1,
            100,
        )
        .unwrap();
    store
        .put_autosave(
            "inst-bounds",
            10,
            1,
            1,
            b"good-state",
            false,
            1_000,
            Some(1),
        )
        .unwrap();

    // Empty payload fails closed with zero state mutation.
    let empty_err = store
        .put_autosave("inst-bounds", 20, 1, 1, b"", false, 2_000, Some(2))
        .unwrap_err();
    assert!(matches!(
        empty_err,
        GamePersistenceStoreError::Contract(GamePersistenceError::EmptyAutosavePayload)
    ));

    // > MAX_AUTOSAVE_PAYLOAD_BYTES fails closed with zero state mutation.
    let huge = vec![0x5a_u8; id_core::game_persistence::MAX_AUTOSAVE_PAYLOAD_BYTES + 1];
    let huge_err = store
        .put_autosave("inst-bounds", 30, 1, 1, &huge, false, 3_000, Some(2))
        .unwrap_err();
    assert!(matches!(
        huge_err,
        GamePersistenceStoreError::Contract(GamePersistenceError::AutosavePayloadTooLarge { .. })
    ));

    let (latest, bytes) = store.latest_autosave("inst-bounds").unwrap().unwrap();
    assert_eq!(latest.seq, 1);
    assert_eq!(bytes, b"good-state");
}

#[test]
fn append_replay_frame_rejects_mismatched_prestored_keyframe_digest() {
    let store = GamePersistenceStore::in_memory().unwrap();
    let init = b"init-state";
    let init_digest = *blake3::hash(init).as_bytes();
    let hdr = ReplayHeader {
        instance_id: "inst-kf".into(),
        app_id: "chess".into(),
        app_version: "1.0.0".into(),
        world_id: "world-kf".into(),
        initial_seed: 1,
        initial_state_blake3: init_digest,
        players: vec!["alice".into()],
        started_at_mono_ms: 100,
        keyframe_interval: 1,
    };
    store.init_replay(&hdr, Some(init)).unwrap();

    // `init_digest` is already stored in gp_blobs_v1, but does NOT match `post_state_blake3`.
    let other_digest = *blake3::hash(b"different-state").as_bytes();
    let bad_frame = ReplayFrame {
        seq: 0,
        tick: 1,
        recorded_at_mono_ms: 200,
        actor_id: "alice".into(),
        action_json: "{}".into(),
        post_state_blake3: other_digest,
        keyframe_blob_id: Some(init_digest),
    };
    let err = store
        .append_replay_frame("inst-kf", bad_frame, None)
        .unwrap_err();
    assert!(matches!(
        err,
        GamePersistenceStoreError::Contract(GamePersistenceError::ReplayKeyframeDigestMismatch {
            seq: 0
        })
    ));
    assert_eq!(store.list_replay_frames("inst-kf").unwrap(), []);
}

#[test]
fn import_snapshot_atomically_replaces_existing_rows() {
    let store = GamePersistenceStore::in_memory().unwrap();
    store
        .create_instance(
            "stale-inst",
            "chess",
            "world-old",
            InstancePersistencePolicy::default_autosaved(),
            1,
            100,
        )
        .unwrap();
    store
        .put_autosave("stale-inst", 1, 1, 1, b"stale-payload", false, 200, Some(1))
        .unwrap();

    let fresh_src = GamePersistenceStore::in_memory().unwrap();
    fresh_src
        .create_instance(
            "fresh-inst",
            "checkers",
            "world-new",
            InstancePersistencePolicy::default_autosaved(),
            1,
            300,
        )
        .unwrap();
    let fresh_snap = fresh_src.export_snapshot().unwrap();

    store.import_snapshot(&fresh_snap).unwrap();
    assert!(store.get_instance("stale-inst").unwrap().is_none());
    assert_eq!(store.list_autosaves("stale-inst").unwrap(), []);
    assert!(store.get_instance("fresh-inst").unwrap().is_some());
    let stale_digest = *blake3::hash(b"stale-payload").as_bytes();
    assert!(store.get_blob_verified(&stale_digest).unwrap().is_none());
}

#[test]
fn delete_fresh_instance_removes_only_unmodified_target() {
    let store = GamePersistenceStore::in_memory().unwrap();
    store
        .create_instance(
            "keep-inst",
            "chess",
            "world-keep",
            InstancePersistencePolicy::default_autosaved(),
            1,
            100,
        )
        .unwrap();
    store
        .create_instance(
            "fresh-inst",
            "checkers",
            "world-fresh",
            InstancePersistencePolicy::default_autosaved(),
            1,
            101,
        )
        .unwrap();

    // Missing instance returns Ok(false).
    assert!(!store.delete_fresh_instance("missing-inst").unwrap());

    // Fresh instance is removed while unrelated instance stays intact.
    assert!(store.delete_fresh_instance("fresh-inst").unwrap());
    assert!(store.get_instance("fresh-inst").unwrap().is_none());
    assert!(store.get_instance("keep-inst").unwrap().is_some());
    assert!(!store.delete_fresh_instance("fresh-inst").unwrap());

    // Refuses to delete an instance with an autosave.
    store
        .create_instance(
            "autosaved-inst",
            "chess",
            "world-auto",
            InstancePersistencePolicy::default_autosaved(),
            1,
            200,
        )
        .unwrap();
    store
        .put_autosave(
            "autosaved-inst",
            1,
            1,
            1,
            b"state-bytes",
            false,
            201,
            Some(1),
        )
        .unwrap();
    assert!(!store.delete_fresh_instance("autosaved-inst").unwrap());
    assert!(store.get_instance("autosaved-inst").unwrap().is_some());

    // Refuses to delete an instance with a policy transition.
    store
        .create_instance(
            "policy-inst",
            "chess",
            "world-pol",
            InstancePersistencePolicy::default_autosaved(),
            1,
            300,
        )
        .unwrap();
    store
        .transition_policy(
            "policy-inst",
            InstancePersistencePolicy::PinnedPermanent {
                pin_reason: "keep".into(),
                pinned_by: [7u8; 32],
                preserve_full_replay: true,
                preserve_all_checkpoints: true,
                replicate_to_hosted: true,
            },
            "tournament",
            [7u8; 32],
            false,
            301,
        )
        .unwrap();
    assert!(!store.delete_fresh_instance("policy-inst").unwrap());
    assert!(store.get_instance("policy-inst").unwrap().is_some());

    // Refuses to delete an instance with a replay header.
    store
        .create_instance(
            "replay-inst",
            "chess",
            "world-rep",
            InstancePersistencePolicy::default_autosaved(),
            1,
            400,
        )
        .unwrap();
    let init = b"init-rep";
    let hdr = ReplayHeader {
        instance_id: "replay-inst".into(),
        app_id: "chess".into(),
        app_version: "1.0.0".into(),
        world_id: "world-rep".into(),
        initial_seed: 1,
        initial_state_blake3: *blake3::hash(init).as_bytes(),
        players: vec!["alice".into()],
        started_at_mono_ms: 400,
        keyframe_interval: 1,
    };
    store.init_replay(&hdr, Some(init)).unwrap();
    assert!(!store.delete_fresh_instance("replay-inst").unwrap());
    assert!(store.get_instance("replay-inst").unwrap().is_some());
    assert!(store.get_instance("keep-inst").unwrap().is_some());
}
