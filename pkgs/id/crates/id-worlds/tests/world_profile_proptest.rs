//! Property-based tests for `id_worlds::world_profile::RichReplicaTracker`
//! invariants (`src/world_profile.rs`, S3.18, #27689, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint,
    RichReplicaEnvelope,
};
use id_worlds::world_profile::{
    MAX_CACHED_ASSETS, MAX_RETAINED_DELTAS, RichReplicaTracker, WorldProfileError,
};
use proptest::prelude::*;

fn valid_cadence() -> InterpolationCadence {
    InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

fn make_asset(id: &str, digest: [u8; 32], immutable: bool) -> AssetDescriptor {
    AssetDescriptor {
        asset_id: id.to_owned(),
        blake3_digest: digest,
        url: format!("https://cdn.example.com/assets/{id}.bin"),
        byte_len: 1024,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Applying a snapshot followed by contiguous deltas advances `head_seq`
    /// monotonically and produces the exact rolling BLAKE3 digest chain; a
    /// subsequent snapshot resets retained deltas and replaces `snapshot_bytes`.
    #[test]
    fn snapshot_and_contiguous_deltas_maintain_rolling_blake3(
        room_num in 0_u16..1000,
        epoch in 1_u64..100,
        base_seq in 0_u64..1000,
        snap_payload in prop::collection::vec(any::<u8>(), 1..=64),
        delta_steps in prop::collection::vec((1_u64..=10, prop::collection::vec(any::<u8>(), 1..=32)), 1..=20),
        next_snap_payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let room_id = format!("room-{room_num}");
        let cadence = valid_cadence();
        let Ok(mut tracker) = RichReplicaTracker::new(room_id.clone(), cadence) else {
            return Err(TestCaseError::fail("tracker constructor failed for valid room"));
        };

        let Ok(snap) = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            base_seq,
            true,
            SyncState::Live,
            cadence,
            1,
            snap_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("snapshot envelope construction failed"));
        };
        let mut expected_hash = snap.payload_blake3;
        prop_assert!(tracker.apply_replica(snap).is_ok());
        prop_assert!(tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), base_seq);
        prop_assert_eq!(tracker.snapshot_bytes(), snap_payload.as_slice());
        prop_assert_eq!(tracker.state_blake3(), expected_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);

        let mut cursor = base_seq;
        for (idx, (step, payload)) in delta_steps.iter().enumerate() {
            let next_seq = cursor + *step;
            let Ok(delta) = RichReplicaEnvelope::new(
                room_id.clone(),
                epoch,
                cursor,
                next_seq,
                false,
                SyncState::Live,
                cadence,
                (idx as u32) + 2,
                payload.clone(),
            ) else {
                return Err(TestCaseError::fail("delta envelope construction failed"));
            };
            let mut hasher = blake3::Hasher::new();
            hasher.update(&expected_hash);
            hasher.update(&delta.payload_blake3);
            expected_hash = *hasher.finalize().as_bytes();

            prop_assert!(tracker.apply_replica(delta).is_ok());
            cursor = next_seq;
            prop_assert_eq!(tracker.head_seq(), cursor);
            prop_assert_eq!(tracker.state_blake3(), expected_hash);
            prop_assert_eq!(
                tracker.retained_delta_count(),
                (idx + 1).min(MAX_RETAINED_DELTAS)
            );
        }

        // Newer snapshot in next epoch clears retained deltas
        let Ok(next_snap) = RichReplicaEnvelope::new(
            room_id,
            epoch + 1,
            0,
            0,
            true,
            SyncState::Live,
            cadence,
            0,
            next_snap_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("next snapshot construction failed"));
        };
        let next_hash = next_snap.payload_blake3;
        prop_assert!(tracker.apply_replica(next_snap).is_ok());
        prop_assert_eq!(tracker.epoch(), epoch + 1);
        prop_assert_eq!(tracker.head_seq(), 0);
        prop_assert_eq!(tracker.retained_delta_count(), 0);
        prop_assert!(!tracker.has_retained_deltas());
        prop_assert_eq!(tracker.snapshot_bytes(), next_snap_payload.as_slice());
        prop_assert_eq!(tracker.state_blake3(), next_hash);
    }

    /// Deltas before initial snapshot, room mismatches, epoch regressions,
    /// epoch jumps, and non-contiguous delta bases are rejected without mutating
    /// committed replica state.
    #[test]
    fn invalid_replica_transitions_rejected_without_state_mutation(
        epoch in 1_u64..100,
        head_seq in 2_u64..500,
        gap in 1_u64..=20,
    ) {
        let room_id = "room-guard".to_owned();
        let cadence = valid_cadence();
        let Ok(mut tracker) = RichReplicaTracker::new(room_id.clone(), cadence) else {
            return Err(TestCaseError::fail("tracker constructor failed"));
        };

        // Delta before initial snapshot -> NoSnapshot
        let Ok(early_delta) = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            1,
            false,
            SyncState::Live,
            cadence,
            1,
            b"early".to_vec(),
        ) else {
            return Err(TestCaseError::fail("early delta construction failed"));
        };
        prop_assert_eq!(
            tracker.apply_replica(early_delta),
            Err(WorldProfileError::NoSnapshot)
        );
        prop_assert!(!tracker.has_snapshot());

        // Room mismatch
        let Ok(wrong_room) = RichReplicaEnvelope::new(
            "room-other".to_owned(),
            epoch,
            0,
            head_seq,
            true,
            SyncState::Live,
            cadence,
            1,
            b"wrong".to_vec(),
        ) else {
            return Err(TestCaseError::fail("wrong room snapshot failed"));
        };
        prop_assert!(matches!(
            tracker.apply_replica(wrong_room),
            Err(WorldProfileError::RoomMismatch { .. })
        ), "expected WorldProfileError::RoomMismatch");
        prop_assert!(!tracker.has_snapshot());

        // Commit valid baseline snapshot
        let Ok(snap) = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            head_seq,
            true,
            SyncState::Live,
            cadence,
            3,
            b"baseline".to_vec(),
        ) else {
            return Err(TestCaseError::fail("baseline snapshot failed"));
        };
        prop_assert!(tracker.apply_replica(snap).is_ok());
        let saved_hash = tracker.state_blake3();

        // Epoch regression on snapshot
        let Ok(reg_snap) = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch - 1,
            0,
            head_seq + 1,
            true,
            SyncState::Live,
            cadence,
            3,
            b"old-epoch".to_vec(),
        ) else {
            return Err(TestCaseError::fail("regressed snapshot failed"));
        };
        prop_assert_eq!(
            tracker.apply_replica(reg_snap),
            Err(WorldProfileError::EpochRegression {
                current: epoch,
                got: epoch - 1,
            })
        );

        // Same-epoch snapshot head_seq regression
        let Ok(seq_reg_snap) = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            head_seq - 1,
            true,
            SyncState::Live,
            cadence,
            3,
            b"old-seq".to_vec(),
        ) else {
            return Err(TestCaseError::fail("seq-regressed snapshot failed"));
        };
        prop_assert!(matches!(
            tracker.apply_replica(seq_reg_snap),
            Err(WorldProfileError::Sequence(_))
        ));

        // Delta epoch jump
        let Ok(jump_delta) = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch + 1,
            head_seq,
            head_seq + 1,
            false,
            SyncState::Live,
            cadence,
            3,
            b"jump".to_vec(),
        ) else {
            return Err(TestCaseError::fail("jump delta failed"));
        };
        prop_assert_eq!(
            tracker.apply_replica(jump_delta),
            Err(WorldProfileError::EpochJump {
                current: epoch,
                got: epoch + 1,
            })
        );

        // Non-contiguous delta base_seq
        let Ok(gap_delta) = RichReplicaEnvelope::new(
            room_id,
            epoch,
            head_seq + gap,
            head_seq + gap + 1,
            false,
            SyncState::Live,
            cadence,
            3,
            b"gap".to_vec(),
        ) else {
            return Err(TestCaseError::fail("gap delta failed"));
        };
        prop_assert!(matches!(
            tracker.apply_replica(gap_delta),
            Err(WorldProfileError::Sequence(_))
        ));

        // State must be completely unchanged
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), head_seq);
        prop_assert_eq!(tracker.state_blake3(), saved_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);
    }

    /// Prefetch queues stay bounded by `MAX_PREFETCH_ROOMS` / `MAX_PREFETCH_CABINETS`,
    /// never duplicate IDs, never downgrade an existing entry's priority, and clear
    /// cleanly via `clear_prefetch`.
    #[test]
    fn prefetch_queues_bounded_deduped_and_priority_monotonic(
        ops in prop::collection::vec((0_u8..48, 0_u8..48, any::<u8>()), 1..=64),
    ) {
        let Ok(mut tracker) = RichReplicaTracker::new("room-prefetch".to_owned(), valid_cadence()) else {
            return Err(TestCaseError::fail("tracker constructor failed"));
        };
        let mut best_room_prio: BTreeMap<String, u8> = BTreeMap::new();

        for (r_idx, c_idx, prio) in ops {
            let room_name = format!("room-p{r_idx}");
            let cab_name = format!("cab-p{c_idx}");
            let hint = PrefetchHint {
                room_ids: vec![room_name.clone()],
                cabinet_ids: vec![cab_name],
                priority: prio,
            };
            prop_assert!(tracker.enqueue_prefetch(hint).is_ok());

            let entry = best_room_prio.entry(room_name).or_insert(prio);
            if prio > *entry {
                *entry = prio;
            }

            prop_assert!(tracker.prefetch_rooms().len() <= MAX_PREFETCH_ROOMS);
            prop_assert!(tracker.prefetch_cabinets().len() <= MAX_PREFETCH_CABINETS);

            let room_ids: BTreeSet<&str> = tracker
                .prefetch_rooms()
                .iter()
                .map(|e| e.id.as_str())
                .collect();
            prop_assert_eq!(room_ids.len(), tracker.prefetch_rooms().len());

            let cab_ids: BTreeSet<&str> = tracker
                .prefetch_cabinets()
                .iter()
                .map(|e| e.id.as_str())
                .collect();
            prop_assert_eq!(cab_ids.len(), tracker.prefetch_cabinets().len());

            for item in tracker.prefetch_rooms() {
                if let Some(&expected_min) = best_room_prio.get(&item.id) {
                    prop_assert!(item.priority <= expected_min);
                }
            }
        }

        tracker.clear_prefetch();
        prop_assert!(tracker.prefetch_rooms().is_empty());
        prop_assert!(tracker.prefetch_cabinets().is_empty());
    }

    /// Immutable asset descriptors reject digest changes and immutability
    /// downgrades while preserving cache accounting invariants.
    #[test]
    fn asset_cache_enforces_immutability_and_slot_accounting(
        asset_num in 0_u16..500,
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(digest_a != digest_b);
        let Ok(mut tracker) = RichReplicaTracker::new("room-assets".to_owned(), valid_cadence()) else {
            return Err(TestCaseError::fail("tracker constructor failed"));
        };
        let imm_id = format!("imm-{asset_num}");
        let mut_id = format!("mut-{asset_num}");

        prop_assert!(tracker.register_asset(make_asset(&imm_id, digest_a, true)).is_ok());
        // Idempotent re-registration with identical digest succeeds
        prop_assert!(tracker.register_asset(make_asset(&imm_id, digest_a, true)).is_ok());
        // Downgrading immutability is refused
        prop_assert_eq!(
            tracker.register_asset(make_asset(&imm_id, digest_a, false)),
            Err(WorldProfileError::ImmutableAssetConflict(imm_id.clone()))
        );
        // Changing digest on immutable asset is refused
        prop_assert_eq!(
            tracker.register_asset(make_asset(&imm_id, digest_b, true)),
            Err(WorldProfileError::ImmutableAssetConflict(imm_id.clone()))
        );

        // Mutable asset can update digest while remaining mutable
        prop_assert!(tracker.register_asset(make_asset(&mut_id, digest_a, false)).is_ok());
        prop_assert!(tracker.register_asset(make_asset(&mut_id, digest_b, false)).is_ok());
        // Upgrading mutable -> immutable with a different digest conflicts
        prop_assert_eq!(
            tracker.register_asset(make_asset(&mut_id, digest_a, true)),
            Err(WorldProfileError::ImmutableAssetConflict(mut_id.clone()))
        );
        // Upgrading mutable -> immutable with matching digest succeeds
        prop_assert!(tracker.register_asset(make_asset(&mut_id, digest_b, true)).is_ok());

        prop_assert_eq!(tracker.asset_count(), 2);
        prop_assert_eq!(tracker.immutable_asset_count(), 2);
        prop_assert_eq!(
            tracker.asset_count() + tracker.remaining_asset_slots(),
            MAX_CACHED_ASSETS
        );
        prop_assert!(tracker.is_asset_cached(&imm_id));
        prop_assert!(tracker.is_asset_cached(&mut_id));
    }

    /// `should_interpolate_step` matches `elapsed_ms >= frame_interval_ms()` for
    /// finite values and returns `false` for `NaN`.
    #[test]
    fn interpolation_step_threshold_and_nan(elapsed_ms in -1000.0_f64..1000.0_f64) {
        let cadence = valid_cadence();
        let Ok(tracker) = RichReplicaTracker::new("room-interp".to_owned(), cadence) else {
            return Err(TestCaseError::fail("tracker constructor failed"));
        };
        prop_assert!(!tracker.should_interpolate_step(f64::NAN));
        prop_assert_eq!(
            tracker.should_interpolate_step(elapsed_ms),
            elapsed_ms >= cadence.frame_interval_ms()
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4))]

    /// Retained delta ring buffer caps strictly at `MAX_RETAINED_DELTAS`.
    #[test]
    fn retained_delta_ring_caps_at_max(extra in 1_usize..=16) {
        let room_id = "room-ring".to_owned();
        let cadence = valid_cadence();
        let Ok(mut tracker) = RichReplicaTracker::new(room_id.clone(), cadence) else {
            return Err(TestCaseError::fail("tracker constructor failed"));
        };
        let Ok(snap) = RichReplicaEnvelope::new(
            room_id.clone(),
            1,
            0,
            0,
            true,
            SyncState::Live,
            cadence,
            1,
            b"snap".to_vec(),
        ) else {
            return Err(TestCaseError::fail("snap failed"));
        };
        prop_assert!(tracker.apply_replica(snap).is_ok());

        let total = MAX_RETAINED_DELTAS + extra;
        for seq in 0..total {
            let Ok(delta) = RichReplicaEnvelope::new(
                room_id.clone(),
                1,
                seq as u64,
                (seq + 1) as u64,
                false,
                SyncState::Live,
                cadence,
                1,
                vec![(seq & 0xff) as u8],
            ) else {
                return Err(TestCaseError::fail("delta failed"));
            };
            prop_assert!(tracker.apply_replica(delta).is_ok());
        }
        prop_assert_eq!(tracker.retained_delta_count(), MAX_RETAINED_DELTAS);
        prop_assert_eq!(tracker.head_seq(), total as u64);
    }
}
