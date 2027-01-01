//! Property-based audit tests for `id_store::instance_persistence::lifecycle_gc`.
//!
//! Covers ephemeral lease window expiry and renewal boundaries, `PinnedPermanent`
//! GC immunity and `id/succeeds` lineage tracking, dual-gate GC (grace window +
//! peer replica frontier ack), monotonic promotion to `PinnedPermanent`, and
//! audited demotion to `Ephemeral`.
//!
//! Refs #22304, #18437.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::game_persistence::{GamePersistenceError, InstancePersistencePolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::BlobObjectStore;
use id_store::graph_gc::{PartitionGcBarrier, PeerReplicaId};
use id_store::instance_persistence::{
    CoordinatorError, DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore,
    InstanceLifecycleCoordinator,
};
use proptest::prelude::*;

fn make_coordinator(
    dir: &std::path::Path,
    grace_ms: u64,
    peers: Vec<PeerReplicaId>,
    key_byte: u8,
) -> InstanceLifecycleCoordinator {
    let store = GamePersistenceStore::open(dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME)).unwrap();
    let blob_store = BlobObjectStore::open(dir.join("blobs.redb")).unwrap();
    let barrier = PartitionGcBarrier::new(grace_ms, peers);
    let signer = SigningKey::from_bytes(&[key_byte; 32]);
    let graph_id = LogicalGraphId::new([key_byte.wrapping_add(1); 32]);
    InstanceLifecycleCoordinator::new(store, blob_store, barrier, signer, "audit-node", graph_id)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// Ephemeral instances refuse non-forced expiry before `created_ms + ttl_ms`,
    /// allow renewal to extend the deadline, reject renewal on `PinnedPermanent`,
    /// and expire cleanly once `now_mono_ms >= deadline`.
    #[test]
    fn ephemeral_lease_window_expiry_and_renewal_boundary(
        created_ms in 1_000_u64..100_000_u64,
        ttl_ms in 500_u64..20_000_u64,
        renew_ttl_ms in 1_000_u64..20_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut coord = make_coordinator(dir.path(), 1_000, vec![], 7);

        let eph = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: ttl_ms,
            grace_after_close_ms: 1_000,
        };
        coord
            .register_instance("inst-eph", "game-a", "world-1", eph, 1, created_ms)
            .unwrap();
        coord
            .record_autosave("inst-eph", 1, 1, 1, &payload, false, created_ms + 1, Some(1), 1)
            .unwrap();

        let deadline = created_ms + ttl_ms;
        // Strictly before deadline, force_close = false must refuse.
        let before = coord.expire_ephemeral_instance("inst-eph", deadline - 1, 1, false);
        prop_assert!(matches!(before, Err(CoordinatorError::CannotExpireInstance { .. })), "expected CannotExpireInstance");

        // Renewing at deadline - 1 shifts the deadline to (deadline - 1) + renew_ttl_ms.
        let renewed = coord
            .renew_ephemeral_lease("inst-eph", renew_ttl_ms, deadline - 1)
            .unwrap();
        let new_deadline = (deadline - 1) + renew_ttl_ms;
        prop_assert!(renewed.is_expired(new_deadline));
        prop_assert!(!renewed.is_expired(new_deadline - 1));

        let before_renewed =
            coord.expire_ephemeral_instance("inst-eph", new_deadline - 1, 1, false);
        prop_assert!(matches!(
            before_renewed,
            Err(CoordinatorError::CannotExpireInstance { .. })
        ), "expected CannotExpireInstance");

        let tombstoned = coord
            .expire_ephemeral_instance("inst-eph", new_deadline, 1, false)
            .unwrap();
        prop_assert_eq!(tombstoned, 1);

        // Permanent instance rejects ephemeral lease renewal with LocalOwnershipCannotExpire.
        let perm = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: "audit-pin".into(),
            pinned_by: [5_u8; 32],
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: false,
        };
        coord
            .register_instance("inst-perm", "game-a", "world-2", perm, 1, created_ms)
            .unwrap();
        let perm_renew = coord.renew_ephemeral_lease("inst-perm", 5_000, created_ms + 10);
        prop_assert!(matches!(
            perm_renew,
            Err(CoordinatorError::Contract(
                GamePersistenceError::LocalOwnershipCannotExpire { .. }
            ))
        ), "expected Contract");
    }

    /// `PinnedPermanent` instances refuse expiration even with `force_close = true`,
    /// chain `n - 1` `id/succeeds` lineage edges across `n` autosaves, and remain
    /// 100% immune to GC sweeps at arbitrarily large timestamps.
    #[test]
    fn pinned_permanent_is_gc_immune_and_chains_lineage(
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..48), 1..=4),
        sweep_delta in 10_000_u64..10_000_000_u64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut coord = make_coordinator(dir.path(), 500, vec![], 11);

        let perm = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: "permanent-invariant".into(),
            pinned_by: [3_u8; 32],
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: true,
        };
        coord
            .register_instance("inst-perm", "chess", "world-perm", perm, 1, 1_000)
            .unwrap();

        for (idx, payload) in payloads.iter().enumerate() {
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

        prop_assert_eq!(coord.tracked_blobs("inst-perm").len(), payloads.len());
        prop_assert_eq!(
            coord.blob_store().succeeds_edges().unwrap().len(),
            payloads.len().saturating_sub(1)
        );

        let forced = coord.expire_ephemeral_instance("inst-perm", 50_000, 1, true);
        prop_assert!(matches!(forced, Err(CoordinatorError::CannotExpireInstance { .. })), "expected CannotExpireInstance");

        let sweep = coord.run_gc_sweep(50_000 + sweep_delta).unwrap();
        prop_assert_eq!(sweep.objects_collected, 0);
        prop_assert_eq!(coord.tracked_blobs("inst-perm").len(), payloads.len());
    }

    /// Ephemeral blobs are collected only after BOTH the grace window has elapsed
    /// AND all registered peer replicas have acknowledged `retraction_epoch`.
    #[test]
    fn ephemeral_gc_requires_both_grace_window_and_peer_ack(
        ttl_ms in 1_000_u64..10_000_u64,
        grace_ms in 1_000_u64..10_000_u64,
        retraction_epoch in 1_u64..10_u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let peer = PeerReplicaId::new("peer-audit-1").unwrap();
        let mut coord = make_coordinator(dir.path(), grace_ms, vec![peer.clone()], 19);

        let eph = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: ttl_ms,
            grace_after_close_ms: grace_ms,
        };
        coord
            .register_instance("inst-e", "arcade", "world-e", eph, 1, 1_000)
            .unwrap();
        coord
            .record_autosave("inst-e", 1, 1, 1, &payload, false, 1_500, Some(1), retraction_epoch)
            .unwrap();

        let expire_at = 1_000 + ttl_ms;
        let tombstoned = coord
            .expire_ephemeral_instance("inst-e", expire_at, retraction_epoch, false)
            .unwrap();
        prop_assert_eq!(tombstoned, 1);

        // Before grace window elapses: 0 collected.
        let sweep_before_grace = coord.run_gc_sweep(expire_at + grace_ms - 1).unwrap();
        prop_assert_eq!(sweep_before_grace.objects_collected, 0);

        // After grace window elapses, still blocked without peer ack.
        let sweep_no_ack = coord.run_gc_sweep(expire_at + grace_ms).unwrap();
        prop_assert_eq!(sweep_no_ack.objects_collected, 0);

        // Once peer acknowledges `retraction_epoch`, GC collects the blob.
        coord
            .record_peer_frontier_ack(&peer, retraction_epoch)
            .unwrap();
        let sweep_after_ack = coord.run_gc_sweep(expire_at + grace_ms).unwrap();
        prop_assert_eq!(sweep_after_ack.objects_collected, 1);
        prop_assert!(coord.tracked_blobs("inst-e").is_empty());
    }

    /// Promoting an `Ephemeral` instance via `promote_to_permanent` clears its
    /// ephemeral lease window and protects its blobs from subsequent GC sweeps.
    #[test]
    fn promote_to_permanent_clears_ephemeral_window_and_protects_blobs(
        ttl_ms in 1_000_u64..10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut coord = make_coordinator(dir.path(), 500, vec![], 23);

        let eph = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: ttl_ms,
            grace_after_close_ms: 500,
        };
        coord
            .register_instance("inst-up", "sim", "world-up", eph, 1, 1_000)
            .unwrap();
        prop_assert!(coord.ephemeral_window("inst-up").is_some());

        coord
            .record_autosave("inst-up", 1, 1, 1, &payload, false, 1_200, Some(1), 1)
            .unwrap();

        let (updated, _transition) = coord
            .promote_to_permanent("inst-up", "user-pinned", [8_u8; 32], true, true, false, 1_500)
            .unwrap();
        prop_assert!(matches!(
            updated.policy,
            InstancePersistencePolicy::PinnedPermanent { .. }
        ), "expected PinnedPermanent");
        prop_assert!(coord.ephemeral_window("inst-up").is_none());

        let expire_res = coord.expire_ephemeral_instance("inst-up", 1_000 + ttl_ms + 5_000, 1, true);
        prop_assert!(matches!(
            expire_res,
            Err(CoordinatorError::CannotExpireInstance { .. })
        ), "expected CannotExpireInstance");

        let sweep = coord.run_gc_sweep(1_000 + ttl_ms + 10_000).unwrap();
        prop_assert_eq!(sweep.objects_collected, 0);
        prop_assert_eq!(coord.tracked_blobs("inst-up").len(), 1);
    }

    /// Demoting a `PinnedPermanent` instance to `Ephemeral` installs a fresh
    /// ephemeral lease window and permits expiration + GC once lease and grace elapse.
    #[test]
    fn demote_policy_to_ephemeral_installs_window_and_allows_gc(
        demote_ttl_ms in 1_000_u64..10_000_u64,
        grace_ms in 500_u64..5_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut coord = make_coordinator(dir.path(), grace_ms, vec![], 29);

        let perm = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: "temp-pin".into(),
            pinned_by: [4_u8; 32],
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: false,
        };
        coord
            .register_instance("inst-dn", "sim", "world-dn", perm, 1, 1_000)
            .unwrap();
        coord
            .record_autosave("inst-dn", 1, 1, 1, &payload, false, 1_200, Some(1), 1)
            .unwrap();

        let next_eph = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: demote_ttl_ms,
            grace_after_close_ms: grace_ms,
        };
        let (updated, _transition) = coord
            .demote_policy("inst-dn", &next_eph, "operator-demote", [4_u8; 32], 2_000, 1)
            .unwrap();
        prop_assert!(matches!(
            updated.policy,
            InstancePersistencePolicy::Ephemeral { .. }
        ), "expected Ephemeral");
        prop_assert!(coord.ephemeral_window("inst-dn").is_some());

        let expire_at = 2_000 + demote_ttl_ms;
        let tombstoned = coord
            .expire_ephemeral_instance("inst-dn", expire_at, 2, false)
            .unwrap();
        prop_assert_eq!(tombstoned, 1);

        let sweep = coord.run_gc_sweep(expire_at + grace_ms).unwrap();
        prop_assert_eq!(sweep.objects_collected, 1);
        prop_assert!(coord.tracked_blobs("inst-dn").is_empty());
    }
}
