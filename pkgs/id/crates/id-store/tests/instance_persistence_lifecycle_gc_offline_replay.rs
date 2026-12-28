#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification tests for `id_store::instance_persistence::lifecycle_gc`
//! (Refs #22304).

use ed25519_dalek::SigningKey;
use id_core::game_persistence::InstancePersistencePolicy;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::BlobObjectStore;
use id_store::graph_gc::{PartitionGcBarrier, PeerReplicaId};
use id_store::instance_persistence::{
    CoordinatorError, DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore,
    InstanceLifecycleCoordinator,
};

fn make_coordinator(
    dir: &std::path::Path,
    grace_ms: u64,
    peers: Vec<PeerReplicaId>,
) -> InstanceLifecycleCoordinator {
    let store = GamePersistenceStore::open(dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let blob_store = BlobObjectStore::open(dir.join("blobs.redb")).unwrap();
    let barrier = PartitionGcBarrier::new(grace_ms, peers);
    let signer = SigningKey::from_bytes(&[0x17_u8; 32]);
    let graph_id = LogicalGraphId::new([0x23_u8; 32]);
    InstanceLifecycleCoordinator::new(store, blob_store, barrier, signer, "replay-node", graph_id)
}

fn ephemeral_policy(ttl_ms: u64, grace_ms: u64) -> InstancePersistencePolicy {
    InstancePersistencePolicy::Ephemeral {
        session_lease_ttl_ms: ttl_ms,
        grace_after_close_ms: grace_ms,
    }
}

fn autosaved_policy() -> InstancePersistencePolicy {
    InstancePersistencePolicy::AutoSaved {
        autosave_every_ticks: 10,
        autosave_interval_ms: 5_000,
        keep_latest_checkpoints: 4,
        keep_replay: true,
        backup_to_hosted: false,
        retention_grace_ms: 500,
    }
}

fn permanent_policy() -> InstancePersistencePolicy {
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "offline-replay-audit".to_owned(),
        pinned_by: [0x99_u8; 32],
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    }
}

#[test]
fn register_and_renew_enforce_liveness_vs_durability_separation() {
    let dir = tempfile::tempdir().unwrap();
    let mut coord = make_coordinator(dir.path(), 5_000, vec![]);

    coord
        .register_instance(
            "eph-1",
            "pong",
            "w1",
            ephemeral_policy(10_000, 5_000),
            1,
            1_000,
        )
        .unwrap();
    coord
        .register_instance("auto-1", "chess", "w1", autosaved_policy(), 1, 1_000)
        .unwrap();
    coord
        .register_instance("perm-1", "go", "w1", permanent_policy(), 1, 1_000)
        .unwrap();

    assert!(coord.ephemeral_window("eph-1").is_some());
    assert!(coord.ephemeral_window("auto-1").is_none());
    assert!(coord.ephemeral_window("perm-1").is_none());
    assert!(coord.write_fence("auto-1").is_some());

    // Renewing an Ephemeral lease succeeds; renewing durable policies must fail closed.
    let renewed = coord.renew_ephemeral_lease("eph-1", 10_000, 6_000).unwrap();
    assert!(renewed.deadline_mono_ms() >= 16_000);
    assert!(matches!(
        coord.renew_ephemeral_lease("auto-1", 10_000, 6_000),
        Err(CoordinatorError::Contract(_))
    ));
    assert!(matches!(
        coord.renew_ephemeral_lease("perm-1", 10_000, 6_000),
        Err(CoordinatorError::Contract(_))
    ));
}

#[test]
fn ephemeral_expiration_refuses_active_lease_unless_force_closed_and_refuses_durable_policies() {
    let dir = tempfile::tempdir().unwrap();
    let mut coord = make_coordinator(dir.path(), 5_000, vec![]);

    coord
        .register_instance(
            "eph-1",
            "pong",
            "w1",
            ephemeral_policy(10_000, 5_000),
            1,
            1_000,
        )
        .unwrap();
    coord
        .register_instance("perm-1", "go", "w1", permanent_policy(), 1, 1_000)
        .unwrap();

    coord
        .record_autosave(
            "eph-1",
            10,
            1,
            1,
            b"ephemeral-state-v1",
            false,
            2_000,
            None,
            1,
        )
        .unwrap();

    // Durable policies can never be expired, even with force_close = true.
    assert!(matches!(
        coord.expire_ephemeral_instance("perm-1", 999_999, 1, true),
        Err(CoordinatorError::CannotExpireInstance { .. })
    ));

    // Active ephemeral lease (expires at 11_000) cannot expire at 5_000 without force_close.
    assert!(matches!(
        coord.expire_ephemeral_instance("eph-1", 5_000, 2, false),
        Err(CoordinatorError::CannotExpireInstance { .. })
    ));

    // At 11_000 (lease elapsed), expiration succeeds and releases the tracked blob's live ref.
    let released = coord
        .expire_ephemeral_instance("eph-1", 11_000, 2, false)
        .unwrap();
    assert_eq!(released, 1);
}

#[test]
fn autosave_write_epoch_fencing_rejects_stale_epoch_replay() {
    let dir = tempfile::tempdir().unwrap();
    let mut coord = make_coordinator(dir.path(), 5_000, vec![]);

    coord
        .register_instance("auto-1", "chess", "w1", autosaved_policy(), 5, 1_000)
        .unwrap();

    coord
        .record_autosave("auto-1", 1, 1, 5, b"state-epoch-5", false, 2_000, None, 1)
        .unwrap();
    assert_eq!(coord.tracked_blobs("auto-1").len(), 1);

    // Replaying an autosave with a stale write_lease_epoch (< 5) must fail closed.
    assert!(
        coord
            .record_autosave("auto-1", 2, 1, 4, b"stale-epoch-4", false, 3_000, None, 1)
            .is_err()
    );
    assert_eq!(coord.tracked_blobs("auto-1").len(), 1);
}

#[test]
fn pinned_permanent_instance_is_immune_to_gc_sweep_after_grace_and_peer_ack() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerReplicaId::new("peer-alpha").unwrap();
    let mut coord = make_coordinator(dir.path(), 1_000, vec![peer.clone()]);

    coord
        .register_instance("perm-1", "go", "w1", permanent_policy(), 1, 1_000)
        .unwrap();
    coord
        .record_autosave(
            "perm-1",
            1,
            1,
            1,
            b"permanent-checkpoint",
            true,
            2_000,
            None,
            1,
        )
        .unwrap();

    coord.record_peer_frontier_ack(&peer, 10).unwrap();
    let report = coord.run_gc_sweep(100_000).unwrap();
    assert!(report.collected_blobs.is_empty());
    assert_eq!(coord.tracked_blobs("perm-1").len(), 1);
    assert!(
        coord.tracked_blobs("perm-1")[0]
            .explicit_pin_label
            .is_some()
    );
    assert!(coord.tracked_blobs("perm-1")[0].storage_pin_label.is_some());
}

#[test]
fn promote_to_permanent_attaches_pins_and_survives_gc_sweep() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerReplicaId::new("peer-beta").unwrap();
    let mut coord = make_coordinator(dir.path(), 1_000, vec![peer.clone()]);

    coord
        .register_instance(
            "eph-2",
            "tetris",
            "w1",
            ephemeral_policy(5_000, 1_000),
            1,
            1_000,
        )
        .unwrap();
    coord
        .record_autosave("eph-2", 5, 1, 1, b"high-score-save", false, 2_000, None, 1)
        .unwrap();

    let (rec, _transition) = coord
        .promote_to_permanent("eph-2", "new-record", [0x55; 32], true, true, true, 3_000)
        .unwrap();
    assert!(matches!(
        rec.policy,
        InstancePersistencePolicy::PinnedPermanent { .. }
    ));
    assert!(coord.ephemeral_window("eph-2").is_none());

    coord.record_peer_frontier_ack(&peer, 10).unwrap();
    let report = coord.run_gc_sweep(50_000).unwrap();
    assert!(report.collected_blobs.is_empty());
    assert_eq!(coord.tracked_blobs("eph-2").len(), 1);
}

#[test]
fn demote_policy_to_ephemeral_unpins_and_allows_post_expiry_gc_collection() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerReplicaId::new("peer-gamma").unwrap();
    let mut coord = make_coordinator(dir.path(), 1_000, vec![peer.clone()]);

    coord
        .register_instance("perm-2", "chess", "w1", permanent_policy(), 1, 1_000)
        .unwrap();
    coord
        .record_autosave("perm-2", 1, 1, 1, b"demotable-save", true, 2_000, None, 1)
        .unwrap();

    let next_eph = ephemeral_policy(2_000, 1_000);
    let (updated, _record) = coord
        .demote_policy(
            "perm-2",
            &next_eph,
            "operator-cleanup",
            [0xaa; 32],
            3_000,
            2,
        )
        .unwrap();
    assert!(matches!(
        updated.policy,
        InstancePersistencePolicy::Ephemeral { .. }
    ));
    assert_eq!(
        coord.tracked_blobs("perm-2")[0]
            .explicit_pin_label
            .as_deref(),
        Some("inst-ephemeral:perm-2:lease")
    );
    assert!(coord.tracked_blobs("perm-2")[0].storage_pin_label.is_none());

    // Expire after lease elapses (3_000 + 2_000 = 5_000), ack peer frontier, then sweep past grace.
    let released = coord
        .expire_ephemeral_instance("perm-2", 5_000, 3, false)
        .unwrap();
    assert_eq!(released, 1);

    let barrier_epoch = coord.barrier().barrier_epoch();
    coord
        .record_peer_frontier_ack(&peer, barrier_epoch)
        .unwrap();
    let report = coord.run_gc_sweep(20_000).unwrap();
    assert_eq!(report.collected_blobs.len(), 1);
    assert!(coord.tracked_blobs("perm-2").is_empty());
}
