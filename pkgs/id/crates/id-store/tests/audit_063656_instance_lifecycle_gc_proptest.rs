#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::instance_persistence::lifecycle_gc`
//! (`pkgs/id/crates/id-store/src/instance_persistence/lifecycle_gc.rs`).
//!
//! Validates Pass 4 liveness-vs-durability separation, ephemeral lease
//! deadlines, GC grace + peer frontier acknowledgement gates, `PinnedPermanent`
//! GC immunity + lineage edges, and promotion resurrection / audited demotion.

use ed25519_dalek::SigningKey;
use id_core::game_persistence::InstancePersistencePolicy;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::{BlobObjectStore, BlobObjectStoreError};
use id_store::graph_gc::{PartitionGcBarrier, PeerReplicaId, PinHoldReason};
use id_store::instance_persistence::{
    CoordinatorError, DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore,
    InstanceLifecycleCoordinator,
};
use proptest::prelude::*;

fn open_coordinator(
    dir: &std::path::Path,
    grace_ms: u64,
    peers: Vec<PeerReplicaId>,
    signer_seed: [u8; 32],
) -> InstanceLifecycleCoordinator {
    let store = GamePersistenceStore::open(dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let blob_store = BlobObjectStore::open(dir.join("blobs.redb")).unwrap();
    let barrier = PartitionGcBarrier::new(grace_ms, peers);
    let signer = SigningKey::from_bytes(&signer_seed);
    let graph_id = LogicalGraphId::new([0x42_u8; 32]);
    InstanceLifecycleCoordinator::new(store, blob_store, barrier, signer, "audit-node", graph_id)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn ephemeral_gc_requires_lease_expiry_grace_and_peer_ack(
        start_ms in 1_000_u64..100_000,
        ttl_ms in 100_u64..20_000,
        grace_ms in 100_u64..20_000,
        retraction_epoch in 1_u64..50,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        signer_seed in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let peer = PeerReplicaId::new("peer-alpha").unwrap();
        let mut coord = open_coordinator(dir.path(), grace_ms, vec![peer.clone()], signer_seed);

        let policy = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: ttl_ms,
            grace_after_close_ms: grace_ms,
        };
        coord
            .register_instance("inst-eph", "game-a", "world-1", policy, 1, start_ms)
            .unwrap();

        let save_ms = start_ms.saturating_add(1);
        coord
            .record_autosave(
                "inst-eph",
                1,
                1,
                1,
                &payload,
                false,
                save_ms,
                Some(1),
                retraction_epoch,
            )
            .unwrap();

        let deadline = start_ms.saturating_add(ttl_ms);
        // Strictly before deadline with force_close=false must fail closed.
        let before_deadline = deadline.saturating_sub(1);
        prop_assert!(
            matches!(
                coord.expire_ephemeral_instance("inst-eph", before_deadline, retraction_epoch, false),
                Err(CoordinatorError::CannotExpireInstance { .. })
            ),
            "expected CannotExpireInstance before the lease deadline"
        );

        // At deadline, expiration tombstones the tracked blob.
        let tombstoned = coord
            .expire_ephemeral_instance("inst-eph", deadline, retraction_epoch, false)
            .unwrap();
        prop_assert_eq!(tombstoned, 1);

        // Before grace window elapses, sweep collects nothing.
        let before_grace = deadline.saturating_add(grace_ms).saturating_sub(1);
        let sweep_early = coord.run_gc_sweep(before_grace).unwrap();
        prop_assert_eq!(sweep_early.objects_collected, 0);

        // After grace window elapses, sweep is still blocked until peer acks retraction_epoch.
        let after_grace = deadline.saturating_add(grace_ms);
        let sweep_unacked = coord.run_gc_sweep(after_grace).unwrap();
        prop_assert_eq!(sweep_unacked.objects_collected, 0);

        // Once peer acks retraction_epoch, GC reclaims the expired ephemeral blob.
        coord
            .record_peer_frontier_ack(&peer, retraction_epoch)
            .unwrap();
        let sweep_done = coord.run_gc_sweep(after_grace).unwrap();
        prop_assert_eq!(sweep_done.objects_collected, 1);
    }

    #[test]
    fn pinned_permanent_is_gc_immune_and_links_lineage_edges(
        checkpoints in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..=4),
        actor in any::<[u8; 32]>(),
        signer_seed in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let peer = PeerReplicaId::new("peer-beta").unwrap();
        let mut coord = open_coordinator(dir.path(), 500, vec![peer.clone()], signer_seed);

        let perm = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: "audit-permanent".to_owned(),
            pinned_by: actor,
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: true,
        };
        coord
            .register_instance("inst-perm", "chess", "world-2", perm, 1, 1_000)
            .unwrap();

        for (idx, payload) in checkpoints.iter().enumerate() {
            let seq = (idx as u64) + 1;
            coord
                .record_autosave(
                    "inst-perm",
                    seq,
                    1,
                    1,
                    payload,
                    false,
                    1_000 + seq * 100,
                    Some(seq),
                    1,
                )
                .unwrap();
        }

        // Consecutive checkpoints link via `id/succeeds` edges.
        prop_assert_eq!(
            coord.blob_store().succeeds_edges().unwrap().len(),
            checkpoints.len().saturating_sub(1)
        );

        // PinnedPermanent cannot be expired even with force_close=true.
        prop_assert!(
            matches!(
                coord.expire_ephemeral_instance("inst-perm", 999_999, 10, true),
                Err(CoordinatorError::CannotExpireInstance { .. })
            ),
            "expected CannotExpireInstance for a PinnedPermanent instance"
        );

        // Even with peer acks and far-future sweep time, zero permanent blobs are collected.
        coord.record_peer_frontier_ack(&peer, 100).unwrap();
        let sweep = coord.run_gc_sweep(999_999).unwrap();
        prop_assert_eq!(sweep.objects_collected, 0);
        prop_assert_eq!(sweep.retained.len(), checkpoints.len());

        let tracked = coord.tracked_blobs("inst-perm").to_vec();
        prop_assert_eq!(tracked.len(), checkpoints.len());
        for blob in tracked {
            prop_assert!(coord.blob_store().has_object(&blob.envelope_id).unwrap());
            prop_assert!(coord.blob_store().has_payload(&blob.content_id).unwrap());
            let retained = sweep
                .retained
                .iter()
                .find(|entry| entry.blob_id == blob.blob_id)
                .unwrap();
            prop_assert!(retained.reasons.contains(&PinHoldReason::LiveGraphReference));
            prop_assert!(retained.reasons.contains(&PinHoldReason::ExplicitPin));
            prop_assert!(
                matches!(
                    coord.blob_store().delete_unpinned_blob(&blob.envelope_id),
                    Err(BlobObjectStoreError::BlobPinned { .. })
                ),
                "expected BlobPinned for a pinned blob"
            );
        }
    }

    #[test]
    fn promotion_resurrects_tombstoned_ephemeral_blobs_and_demotion_is_audited(
        payload in prop::collection::vec(any::<u8>(), 1..96),
        actor in any::<[u8; 32]>(),
        signer_seed in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let peer = PeerReplicaId::new("peer-gamma").unwrap();
        let mut coord = open_coordinator(dir.path(), 5_000, vec![peer.clone()], signer_seed);

        let eph = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: 10_000,
            grace_after_close_ms: 5_000,
        };
        coord
            .register_instance("inst-promo", "puzzle", "world-3", eph, 1, 1_000)
            .unwrap();
        coord
            .record_autosave("inst-promo", 1, 1, 1, &payload, false, 2_000, Some(1), 1)
            .unwrap();

        // Expire ephemeral instance so its blob is tombstoned (within grace window).
        let tombstoned = coord
            .expire_ephemeral_instance("inst-promo", 11_000, 1, false)
            .unwrap();
        prop_assert_eq!(tombstoned, 1);

        // Promote to PinnedPermanent before sweep: resurrects tombstoned blob.
        let (promoted_rec, promo_tx) = coord
            .promote_to_permanent(
                "inst-promo",
                "preserve-run",
                actor,
                true,
                true,
                false,
                12_000,
            )
            .unwrap();
        prop_assert!(
            matches!(
                promoted_rec.policy,
                InstancePersistencePolicy::PinnedPermanent { .. }
            ),
            "expected promoted policy to be PinnedPermanent"
        );
        prop_assert_eq!(promo_tx.instance_id, "inst-promo");

        // After ack + far-future sweep, resurrected blob survives.
        coord.record_peer_frontier_ack(&peer, 5).unwrap();
        let sweep_after_promo = coord.run_gc_sweep(50_000).unwrap();
        prop_assert_eq!(sweep_after_promo.objects_collected, 0);

        // Audited demotion back to AutoSaved succeeds and records a transition.
        let autosaved = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 10,
            autosave_interval_ms: 5_000,
            keep_latest_checkpoints: 2,
            keep_replay: true,
            backup_to_hosted: false,
            retention_grace_ms: 500,
        };
        let (demoted_rec, demote_tx) = coord
            .demote_policy(
                "inst-promo",
                &autosaved,
                "operator-demote",
                actor,
                60_000,
                6,
            )
            .unwrap();
        prop_assert_eq!(demoted_rec.policy, autosaved);
        prop_assert_eq!(demote_tx.instance_id, "inst-promo");
    }
}
