//! Property-based integration tests for `id_worlds::world_profile`
//! covering `RichReplicaTracker` snapshot/delta sequence & epoch guards,
//! room-mismatch refusal, bounded asset-cache accounting and immutable
//! conflict detection, and `WorldProfileError` classifier consistency.

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{AssetDescriptor, InterpolationCadence, RichReplicaEnvelope};
use id_worlds::world_profile::{MAX_CACHED_ASSETS, RichReplicaTracker, WorldProfileError};
use proptest::prelude::*;

fn room_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,18}"
}

fn asset_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

fn valid_cadence() -> InterpolationCadence {
    InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

fn make_asset(id: &str, digest_byte: u8, immutable: bool) -> AssetDescriptor {
    AssetDescriptor {
        asset_id: id.to_owned(),
        blake3_digest: [digest_byte; 32],
        url: format!("https://cdn.example.com/assets/{id}.bin"),
        byte_len: 1024,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #[test]
    fn prop_delta_before_snapshot_and_room_mismatch_rejected(
        room_a in room_id_strategy(),
        room_b in room_id_strategy(),
        epoch in 1u64..100u64,
        seq in 1u64..1_000u64,
    ) {
        prop_assume!(room_a != room_b);
        let tracker_res = RichReplicaTracker::new(room_a.clone(), valid_cadence());
        prop_assert!(tracker_res.is_ok());
        if let Ok(mut tracker) = tracker_res {
            // Delta before initial snapshot returns NoSnapshot.
            let delta = RichReplicaEnvelope::new(
                room_a.clone(),
                epoch,
                0,
                seq,
                false,
                SyncState::Live,
                valid_cadence(),
                1,
                b"delta".to_vec(),
            );
            prop_assert!(delta.is_ok());
            if let Ok(env) = delta {
                let err = tracker.apply_replica(env);
                prop_assert_eq!(&err, &Err(WorldProfileError::NoSnapshot));
                if let Err(e) = &err {
                    prop_assert_eq!(e.code(), "no_snapshot");
                    prop_assert!(e.is_sequence_or_epoch_error());
                    prop_assert!(!e.is_asset_cache_error());
                }
            }

            // Snapshot for a different room returns RoomMismatch.
            let foreign = RichReplicaEnvelope::new(
                room_b.clone(),
                epoch,
                0,
                seq,
                true,
                SyncState::Live,
                valid_cadence(),
                1,
                b"snap".to_vec(),
            );
            prop_assert!(foreign.is_ok());
            if let Ok(env) = foreign {
                let err = tracker.apply_replica(env);
                prop_assert_eq!(
                    err,
                    Err(WorldProfileError::RoomMismatch {
                        expected: room_a,
                        got: room_b,
                    })
                );
            }
            prop_assert!(!tracker.has_snapshot());
        }
    }

    #[test]
    fn prop_snapshot_then_monotonic_deltas_advance_head_seq_and_reject_regression(
        room in room_id_strategy(),
        epoch in 1u64..50u64,
        base_seq in 1u64..500u64,
        step_count in 1usize..=8usize,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let tracker_res = RichReplicaTracker::new(room.clone(), valid_cadence());
        prop_assert!(tracker_res.is_ok());
        if let Ok(mut tracker) = tracker_res {
            let snap_res = RichReplicaEnvelope::new(
                room.clone(),
                epoch,
                0,
                base_seq,
                true,
                SyncState::Live,
                valid_cadence(),
                3,
                payload.clone(),
            );
            prop_assert!(snap_res.is_ok());
            if let Ok(snap) = snap_res {
                prop_assert_eq!(tracker.apply_replica(snap), Ok(()));
                prop_assert!(tracker.has_snapshot());
                prop_assert_eq!(tracker.epoch(), epoch);
                prop_assert_eq!(tracker.head_seq(), base_seq);
                prop_assert_eq!(tracker.snapshot_bytes(), payload.as_slice());
            }

            let mut cur_seq = base_seq;
            for _ in 0..step_count {
                let next_seq = cur_seq.saturating_add(1);
                let delta_res = RichReplicaEnvelope::new(
                    room.clone(),
                    epoch,
                    cur_seq,
                    next_seq,
                    false,
                    SyncState::Live,
                    valid_cadence(),
                    3,
                    b"d".to_vec(),
                );
                prop_assert!(delta_res.is_ok());
                if let Ok(delta) = delta_res {
                    prop_assert_eq!(tracker.apply_replica(delta), Ok(()));
                    cur_seq = next_seq;
                    prop_assert_eq!(tracker.head_seq(), cur_seq);
                }
            }
            prop_assert_eq!(tracker.retained_delta_count(), step_count);

            // Regressing epoch is refused without changing head_seq.
            if epoch > 1 {
                let reg_res = RichReplicaEnvelope::new(
                    room,
                    epoch - 1,
                    0,
                    cur_seq.saturating_add(1),
                    true,
                    SyncState::Live,
                    valid_cadence(),
                    1,
                    b"old".to_vec(),
                );
                prop_assert!(reg_res.is_ok());
                if let Ok(reg) = reg_res {
                    prop_assert_eq!(
                        tracker.apply_replica(reg),
                        Err(WorldProfileError::EpochRegression {
                            current: epoch,
                            got: epoch - 1,
                        })
                    );
                    prop_assert_eq!(tracker.head_seq(), cur_seq);
                }
            }
        }
    }

    #[test]
    fn prop_asset_cache_accounting_and_immutable_conflict(
        room in room_id_strategy(),
        asset_id in asset_id_strategy(),
        digest_a in any::<u8>(),
        digest_b in any::<u8>(),
    ) {
        prop_assume!(digest_a != digest_b);
        let tracker_res = RichReplicaTracker::new(room, valid_cadence());
        prop_assert!(tracker_res.is_ok());
        if let Ok(mut tracker) = tracker_res {
            prop_assert_eq!(tracker.asset_count(), 0);
            prop_assert_eq!(tracker.remaining_asset_slots(), MAX_CACHED_ASSETS);

            let imm = make_asset(&asset_id, digest_a, true);
            prop_assert_eq!(tracker.register_asset(imm.clone()), Ok(()));
            prop_assert_eq!(tracker.asset_count(), 1);
            prop_assert_eq!(tracker.immutable_asset_count(), 1);
            prop_assert_eq!(
                tracker.remaining_asset_slots(),
                MAX_CACHED_ASSETS.saturating_sub(1)
            );
            prop_assert!(tracker.is_asset_cached(&asset_id));

            // Re-registering identical immutable descriptor is idempotent.
            prop_assert_eq!(tracker.register_asset(imm), Ok(()));
            prop_assert_eq!(tracker.asset_count(), 1);

            // Mutating digest on immutable asset fails with ImmutableAssetConflict.
            let changed = make_asset(&asset_id, digest_b, true);
            let conflict = tracker.register_asset(changed);
            prop_assert_eq!(
                &conflict,
                &Err(WorldProfileError::ImmutableAssetConflict(asset_id))
            );
            if let Err(e) = &conflict {
                prop_assert!(e.is_asset_cache_error());
                prop_assert!(!e.is_sequence_or_epoch_error());
                prop_assert_eq!(e.code(), "immutable_asset_conflict");
            }
        }
    }
}
