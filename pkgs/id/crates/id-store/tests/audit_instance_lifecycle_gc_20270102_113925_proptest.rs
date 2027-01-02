//! Property-based audit tests for `id_store::instance_persistence::lifecycle_gc`.
//!
//! Verifies:
//! 1. `AutoSaved` rolling retention prunes excess non-milestone checkpoints,
//!    preserves milestones, and never resurrects retention-retired blobs on
//!    monotonic promotion to `PinnedPermanent`.
//! 2. Audited demotion from `PinnedPermanent` to `AutoSaved` fails closed on
//!    blank reason or zero actor, retires excess oldest non-milestones,
//!    preserves milestones and latest checkpoints, and enables GC collection
//!    of retired blobs only.
//! 3. Ephemeral blobs tombstoned on expiration are cleanly resurrected if
//!    promoted to `PinnedPermanent` before GC sweep collects them.
//! 4. `WriteEpoch` fencing advances monotonically and rejects stale epochs
//!    without mutating tracked blobs.
//! 5. Zero-blob `PinnedPermanent` -> `Ephemeral` demotion installs an accurate
//!    `LocalLeaseWindow` and `force_close = true` clears it returning `0`.
//!
//! Refs #22304, #18437.

use ed25519_dalek::SigningKey;
use id_core::game_persistence::InstancePersistencePolicy;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::BlobObjectStore;
use id_store::graph_gc::{PartitionGcBarrier, PeerReplicaId};
use id_store::instance_persistence::lifecycle_gc::TrackedBlobKind;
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
) -> Result<InstanceLifecycleCoordinator, String> {
    let store = GamePersistenceStore::open(dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME))
        .map_err(|err| format!("open GamePersistenceStore failed: {err}"))?;
    let blob_store = BlobObjectStore::open(dir.join("blobs.redb"))
        .map_err(|err| format!("open BlobObjectStore failed: {err}"))?;
    let barrier = PartitionGcBarrier::new(grace_ms, peers);
    let signer = SigningKey::from_bytes(&[key_byte; 32]);
    let graph_id = LogicalGraphId::new([key_byte.wrapping_add(1); 32]);
    Ok(InstanceLifecycleCoordinator::new(
        store,
        blob_store,
        barrier,
        signer,
        "audit-113925-node",
        graph_id,
    ))
}

fn tagged_payload(seq: u64, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(body);
    out
}

fn autosaved_policy(keep_latest: u32, grace_ms: u64) -> InstancePersistencePolicy {
    InstancePersistencePolicy::AutoSaved {
        autosave_every_ticks: 10,
        autosave_interval_ms: 5_000,
        keep_latest_checkpoints: keep_latest,
        keep_replay: true,
        backup_to_hosted: false,
        retention_grace_ms: grace_ms,
    }
}

fn permanent_policy(reason: &str, actor: [u8; 32]) -> InstancePersistencePolicy {
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: reason.to_owned(),
        pinned_by: actor,
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    /// `AutoSaved` rolling retention retires non-milestone checkpoints beyond
    /// `keep_latest_checkpoints`, preserves milestones, refuses expiration even
    /// with `force_close = true`, and never resurrects retired blobs on
    /// `promote_to_permanent`.
    #[test]
    fn autosaved_rolling_retention_prunes_non_milestones_and_never_resurrects_on_promote(
        flags in prop::collection::vec(any::<bool>(), 3..=6),
        keep_latest in 1_u32..=2_u32,
        grace_ms in 500_u64..3_000_u64,
        body in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let Ok(mut coord) = make_coordinator(dir.path(), grace_ms, Vec::new(), 0x29) else {
            return Err(TestCaseError::fail("coordinator setup failed"));
        };

        let policy = autosaved_policy(keep_latest, grace_ms);
        if let Err(err) = coord.register_instance("inst-auto", "rpg", "world-auto", policy, 1, 1_000) {
            return Err(TestCaseError::fail(format!("register_instance failed: {err}")));
        }

        let mut non_milestone_count = 0_usize;
        for (idx, is_milestone) in flags.iter().copied().enumerate() {
            let Ok(idx_u64) = u64::try_from(idx) else {
                return Err(TestCaseError::fail("idx conversion failed"));
            };
            let seq = idx_u64.saturating_add(1);
            let payload = tagged_payload(seq, &body);
            let now_ms = 1_000_u64.saturating_add(seq.saturating_mul(100));
            if let Err(err) = coord.record_autosave(
                "inst-auto",
                seq,
                1,
                1,
                &payload,
                is_milestone,
                now_ms,
                Some(seq),
                1,
            ) {
                return Err(TestCaseError::fail(format!("record_autosave {seq} failed: {err}")));
            }
            if !is_milestone {
                non_milestone_count = non_milestone_count.saturating_add(1);
            }
        }

        // AutoSaved is locally owned and must fail closed on expiration even with force_close.
        let expire_res = coord.expire_ephemeral_instance("inst-auto", 99_999, 1, true);
        let expire_refused = matches!(
            expire_res,
            Err(CoordinatorError::CannotExpireInstance { .. })
        );
        prop_assert!(expire_refused);

        let keep_usize = usize::try_from(keep_latest).unwrap_or(usize::MAX).max(1);
        let expected_retired = non_milestone_count.saturating_sub(keep_usize);
        let expected_surviving = flags.len().saturating_sub(expected_retired);

        let retired_before_promote = coord
            .tracked_blobs("inst-auto")
            .iter()
            .filter(|b| b.retired_by_retention)
            .count();
        prop_assert_eq!(retired_before_promote, expected_retired);

        for blob in coord.tracked_blobs("inst-auto") {
            if matches!(blob.kind, TrackedBlobKind::Autosave { milestone: true, .. }) {
                prop_assert!(!blob.retired_by_retention);
                prop_assert!(blob.live_ref_label.is_some());
                prop_assert!(blob.storage_pin_label.is_some());
            } else if blob.retired_by_retention {
                prop_assert!(blob.live_ref_label.is_none());
                prop_assert!(blob.explicit_pin_label.is_none());
                prop_assert!(blob.storage_pin_label.is_none());
            }
        }

        // Promoting to PinnedPermanent must pin surviving blobs without resurrecting retired ones.
        if let Err(err) = coord.promote_to_permanent(
            "inst-auto",
            "archive-campaign",
            [0x42_u8; 32],
            true,
            true,
            false,
            5_000,
        ) {
            return Err(TestCaseError::fail(format!("promote_to_permanent failed: {err}")));
        }

        for blob in coord.tracked_blobs("inst-auto") {
            if blob.retired_by_retention {
                prop_assert!(blob.live_ref_label.is_none());
                prop_assert!(blob.explicit_pin_label.is_none());
                prop_assert!(blob.storage_pin_label.is_none());
            } else {
                prop_assert!(blob.live_ref_label.is_some());
                prop_assert!(blob.explicit_pin_label.is_some());
                prop_assert!(blob.storage_pin_label.is_some());
            }
        }

        // Sweep well past grace collects exactly the retention-retired blobs.
        let Ok(report) = coord.run_gc_sweep(50_000_u64.saturating_add(grace_ms)) else {
            return Err(TestCaseError::fail("run_gc_sweep failed"));
        };
        prop_assert_eq!(report.objects_collected, expected_retired);
        prop_assert_eq!(coord.tracked_blobs("inst-auto").len(), expected_surviving);
    }

    /// Demoting `PinnedPermanent` -> `AutoSaved` rejects blank reason or zero
    /// actor, retires excess oldest non-milestones, keeps milestones + latest
    /// `keep_latest_checkpoints`, and allows GC to collect only the retired set.
    #[test]
    fn demote_permanent_to_autosaved_prunes_excess_non_milestones_preserves_milestones(
        flags in prop::collection::vec(any::<bool>(), 3..=6),
        keep_latest in 1_u32..=2_u32,
        grace_ms in 500_u64..3_000_u64,
        body in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let Ok(mut coord) = make_coordinator(dir.path(), grace_ms, Vec::new(), 0x37) else {
            return Err(TestCaseError::fail("coordinator setup failed"));
        };

        let perm = permanent_policy("initial-pin", [0x11_u8; 32]);
        if let Err(err) = coord.register_instance("inst-dem", "sim", "world-dem", perm, 1, 1_000) {
            return Err(TestCaseError::fail(format!("register_instance failed: {err}")));
        }

        let mut non_milestone_count = 0_usize;
        for (idx, is_milestone) in flags.iter().copied().enumerate() {
            let Ok(idx_u64) = u64::try_from(idx) else {
                return Err(TestCaseError::fail("idx conversion failed"));
            };
            let seq = idx_u64.saturating_add(1);
            let payload = tagged_payload(seq, &body);
            if let Err(err) = coord.record_autosave(
                "inst-dem",
                seq,
                1,
                1,
                &payload,
                is_milestone,
                1_000_u64.saturating_add(seq.saturating_mul(100)),
                Some(seq),
                1,
            ) {
                return Err(TestCaseError::fail(format!("record_autosave {seq} failed: {err}")));
            }
            if !is_milestone {
                non_milestone_count = non_milestone_count.saturating_add(1);
            }
        }

        let target_auto = autosaved_policy(keep_latest, grace_ms);

        // Blank reason and zero actor must both fail closed.
        prop_assert!(
            coord
                .demote_policy("inst-dem", &target_auto, "   ", [0x22_u8; 32], 4_000, 2)
                .is_err()
        );
        prop_assert!(
            coord
                .demote_policy("inst-dem", &target_auto, "valid-reason", [0_u8; 32], 4_000, 2)
                .is_err()
        );

        let Ok((updated, _record)) = coord.demote_policy(
            "inst-dem",
            &target_auto,
            "operator-downgrade",
            [0x22_u8; 32],
            5_000,
            2,
        ) else {
            return Err(TestCaseError::fail("valid demote_policy failed"));
        };
        let demoted_to_autosaved = matches!(
            updated.policy,
            InstancePersistencePolicy::AutoSaved { .. }
        );
        prop_assert!(demoted_to_autosaved);
        prop_assert!(coord.ephemeral_window("inst-dem").is_none());

        let keep_usize = usize::try_from(keep_latest).unwrap_or(usize::MAX).max(1);
        let expected_retired = non_milestone_count.saturating_sub(keep_usize);
        let expected_surviving = flags.len().saturating_sub(expected_retired);

        let retired_count = coord
            .tracked_blobs("inst-dem")
            .iter()
            .filter(|b| b.retired_by_retention)
            .count();
        prop_assert_eq!(retired_count, expected_retired);

        for blob in coord.tracked_blobs("inst-dem") {
            if !blob.retired_by_retention {
                prop_assert!(blob.live_ref_label.is_some());
                prop_assert!(blob.storage_pin_label.is_some());
                prop_assert!(blob.explicit_pin_label.is_none());
            }
        }

        let Ok(report) = coord.run_gc_sweep(5_000_u64.saturating_add(grace_ms).saturating_add(1)) else {
            return Err(TestCaseError::fail("run_gc_sweep failed"));
        };
        prop_assert_eq!(report.objects_collected, expected_retired);
        prop_assert_eq!(coord.tracked_blobs("inst-dem").len(), expected_surviving);
    }

    /// Ephemeral blobs tombstoned by `expire_ephemeral_instance` are cleanly
    /// resurrected by `promote_to_permanent` if promoted before GC collects them.
    #[test]
    fn ephemeral_tombstone_resurrection_on_promote_before_gc_sweep(
        count in 1_usize..=3_usize,
        ttl_ms in 1_000_u64..8_000_u64,
        grace_ms in 1_000_u64..8_000_u64,
        body in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let Ok(mut coord) = make_coordinator(dir.path(), grace_ms, Vec::new(), 0x4b) else {
            return Err(TestCaseError::fail("coordinator setup failed"));
        };

        let eph = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: ttl_ms,
            grace_after_close_ms: grace_ms,
        };
        if let Err(err) = coord.register_instance("inst-res", "arcade", "world-res", eph, 1, 1_000) {
            return Err(TestCaseError::fail(format!("register_instance failed: {err}")));
        }

        for idx in 0..count {
            let Ok(idx_u64) = u64::try_from(idx) else {
                return Err(TestCaseError::fail("idx conversion failed"));
            };
            let seq = idx_u64.saturating_add(1);
            let payload = tagged_payload(seq, &body);
            if let Err(err) = coord.record_autosave(
                "inst-res",
                seq,
                1,
                1,
                &payload,
                false,
                1_000_u64.saturating_add(seq.saturating_mul(50)),
                Some(seq),
                1,
            ) {
                return Err(TestCaseError::fail(format!("record_autosave failed: {err}")));
            }
        }

        let expire_at = 1_000_u64.saturating_add(ttl_ms);
        let Ok(tombstoned) = coord.expire_ephemeral_instance("inst-res", expire_at, 2, false) else {
            return Err(TestCaseError::fail("expire_ephemeral_instance failed"));
        };
        prop_assert_eq!(tombstoned, count);
        prop_assert!(coord.ephemeral_window("inst-res").is_none());

        // Promote before grace elapses: tombstoned blobs must be resurrected and pinned.
        let promote_at = expire_at.saturating_add(grace_ms / 2);
        if let Err(err) = coord.promote_to_permanent(
            "inst-res",
            "saved-before-sweep",
            [0x77_u8; 32],
            true,
            true,
            false,
            promote_at,
        ) {
            return Err(TestCaseError::fail(format!("promote_to_permanent failed: {err}")));
        }

        prop_assert_eq!(coord.tracked_blobs("inst-res").len(), count);
        for blob in coord.tracked_blobs("inst-res") {
            prop_assert!(blob.live_ref_label.is_some());
            prop_assert!(blob.explicit_pin_label.is_some());
            prop_assert!(blob.storage_pin_label.is_some());
        }

        // Sweep well past grace collects 0 blobs.
        let Ok(report) = coord.run_gc_sweep(expire_at.saturating_add(grace_ms).saturating_add(10_000)) else {
            return Err(TestCaseError::fail("run_gc_sweep failed"));
        };
        prop_assert_eq!(report.objects_collected, 0);
        prop_assert_eq!(coord.tracked_blobs("inst-res").len(), count);
    }

    /// `WriteEpoch` fencing advances monotonically on committed autosaves and
    /// rejects any stale epoch (`< active_epoch`) with `CoordinatorError::Lease`
    /// without mutating `tracked_blobs`.
    #[test]
    fn write_epoch_fence_is_monotonic_and_rejects_stale_epochs(
        e0 in 2_u64..50_u64,
        delta in 0_u64..25_u64,
        stale_offset in 1_u64..50_u64,
        body in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let Ok(mut coord) = make_coordinator(dir.path(), 1_000, Vec::new(), 0x5c) else {
            return Err(TestCaseError::fail("coordinator setup failed"));
        };

        let policy = autosaved_policy(4, 1_000);
        if let Err(err) = coord.register_instance("inst-fence", "chess", "world-f", policy, e0, 1_000) {
            return Err(TestCaseError::fail(format!("register_instance failed: {err}")));
        }
        prop_assert!(coord.write_fence("inst-fence").is_some());

        let e1 = e0.saturating_add(delta);
        let p1 = tagged_payload(1, &body);
        if let Err(err) = coord.record_autosave("inst-fence", 1, 1, e1, &p1, false, 1_500, Some(1), 1) {
            return Err(TestCaseError::fail(format!("record_autosave at e1 failed: {err}")));
        }
        prop_assert_eq!(coord.tracked_blobs("inst-fence").len(), 1);

        let stale_epoch = e1.saturating_sub(stale_offset).min(e1.saturating_sub(1));
        let p2 = tagged_payload(2, &body);
        let stale_res = coord.record_autosave("inst-fence", 2, 1, stale_epoch, &p2, false, 2_000, Some(2), 1);
        prop_assert!(matches!(stale_res, Err(CoordinatorError::Lease(_))));
        prop_assert_eq!(coord.tracked_blobs("inst-fence").len(), 1);
    }

    /// Demoting a 0-blob `PinnedPermanent` instance to `Ephemeral` installs an
    /// accurate `LocalLeaseWindow`, and `force_close = true` returns `Ok(0)` and
    /// clears `ephemeral_window`.
    #[test]
    fn zero_blob_demote_to_ephemeral_installs_window_and_force_close_clears_it(
        t0 in 1_000_u64..50_000_u64,
        ttl_ms in 500_u64..20_000_u64,
        grace_ms in 500_u64..5_000_u64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let Ok(mut coord) = make_coordinator(dir.path(), grace_ms, Vec::new(), 0x6d) else {
            return Err(TestCaseError::fail("coordinator setup failed"));
        };

        let perm = permanent_policy("zero-blob-pin", [0x33_u8; 32]);
        if let Err(err) = coord.register_instance("inst-zero", "go", "world-z", perm, 1, t0) {
            return Err(TestCaseError::fail(format!("register_instance failed: {err}")));
        }
        prop_assert!(coord.ephemeral_window("inst-zero").is_none());
        prop_assert!(coord.tracked_blobs("inst-zero").is_empty());

        let eph = InstancePersistencePolicy::Ephemeral {
            session_lease_ttl_ms: ttl_ms,
            grace_after_close_ms: grace_ms,
        };
        let demote_at = t0.saturating_add(100);
        if let Err(err) = coord.demote_policy(
            "inst-zero",
            &eph,
            "release-unused-instance",
            [0x44_u8; 32],
            demote_at,
            2,
        ) {
            return Err(TestCaseError::fail(format!("demote_policy failed: {err}")));
        }

        let Some(window) = coord.ephemeral_window("inst-zero") else {
            return Err(TestCaseError::fail("expected ephemeral_window after demote"));
        };
        let deadline = demote_at.saturating_add(ttl_ms);
        prop_assert!(window.is_expired(deadline));
        prop_assert!(!window.is_expired(deadline.saturating_sub(1)));

        let Ok(tombstoned) = coord.expire_ephemeral_instance("inst-zero", demote_at, 3, true) else {
            return Err(TestCaseError::fail("force_close on 0-blob ephemeral failed"));
        };
        prop_assert_eq!(tombstoned, 0);
        prop_assert!(coord.ephemeral_window("inst-zero").is_none());
    }
}
