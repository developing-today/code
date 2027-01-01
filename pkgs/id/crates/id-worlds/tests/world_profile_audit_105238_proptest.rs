//! Additive property-based and boundary tests for `id_worlds::world_profile`
//! (`RichReplicaTracker`, `WorldProfileError`, bounded prefetch queues, and
//! R2/CDN asset descriptor cache invariants; Refs #20785).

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

fn valid_cadence_strategy() -> impl Strategy<Value = InterpolationCadence> {
    (
        30_u16..=60_u16,
        1_u16..=240_u16,
        0_u16..=500_u16,
        1_u8..=16_u8,
    )
        .prop_map(
            |(target_hz, tick_rate_hz, max_extrapolation_ms, jitter_buffer_frames)| {
                InterpolationCadence {
                    target_hz,
                    tick_rate_hz,
                    max_extrapolation_ms,
                    jitter_buffer_frames,
                }
            },
        )
}

const fn default_cadence() -> InterpolationCadence {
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_snapshot_then_contiguous_deltas_match_rolling_blake3_and_cap_retention(
        cadence in valid_cadence_strategy(),
        epoch in 0_u64..1000_u64,
        init_seq in 0_u64..1000_u64,
        snap_payload in proptest::collection::vec(any::<u8>(), 0..=64),
        delta_steps in proptest::collection::vec(
            (1_u64..=16_u64, proptest::collection::vec(any::<u8>(), 0..=32), 0_u32..=500_u32),
            1..=140,
        ),
        next_snap_payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let Ok(mut tracker) = RichReplicaTracker::new("room-audit".to_owned(), cadence) else {
            return Err(TestCaseError::fail("valid room_id and cadence must construct tracker"));
        };

        let Ok(snap) = RichReplicaEnvelope::new(
            "room-audit".to_owned(),
            epoch,
            0,
            init_seq,
            true,
            SyncState::Live,
            cadence,
            1,
            snap_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("valid snapshot envelope must construct"));
        };

        let mut expected_hash = snap.payload_blake3;
        prop_assert!(tracker.apply_replica(snap).is_ok());
        prop_assert!(tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), init_seq);
        prop_assert_eq!(tracker.snapshot_bytes(), snap_payload.as_slice());
        prop_assert_eq!(tracker.state_blake3(), expected_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);
        prop_assert!(!tracker.has_retained_deltas());

        let mut cur_seq = init_seq;
        for (idx, (step, payload, entity_count)) in delta_steps.iter().enumerate() {
            let next_seq = cur_seq.saturating_add(*step);
            if next_seq <= cur_seq {
                break;
            }
            let Ok(delta) = RichReplicaEnvelope::new(
                "room-audit".to_owned(),
                epoch,
                cur_seq,
                next_seq,
                false,
                SyncState::Live,
                cadence,
                *entity_count,
                payload.clone(),
            ) else {
                return Err(TestCaseError::fail("valid contiguous delta must construct"));
            };

            let mut hasher = blake3::Hasher::new();
            hasher.update(&expected_hash);
            hasher.update(&delta.payload_blake3);
            expected_hash = *hasher.finalize().as_bytes();

            prop_assert!(tracker.apply_replica(delta).is_ok());
            cur_seq = next_seq;

            let applied_so_far = idx.saturating_add(1);
            let expected_retained = applied_so_far.min(MAX_RETAINED_DELTAS);
            prop_assert_eq!(tracker.head_seq(), cur_seq);
            prop_assert_eq!(tracker.entity_count(), *entity_count);
            prop_assert_eq!(tracker.state_blake3(), expected_hash);
            prop_assert!(tracker.has_retained_deltas());
            prop_assert_eq!(tracker.retained_delta_count(), expected_retained);
        }

        // Applying a fresh snapshot at the next epoch clears retained deltas and replaces state.
        let next_epoch = epoch.saturating_add(1);
        let Ok(next_snap) = RichReplicaEnvelope::new(
            "room-audit".to_owned(),
            next_epoch,
            0,
            0,
            true,
            SyncState::Stale,
            cadence,
            0,
            next_snap_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("valid next-epoch snapshot must construct"));
        };
        let next_hash = next_snap.payload_blake3;
        prop_assert!(tracker.apply_replica(next_snap).is_ok());
        prop_assert_eq!(tracker.epoch(), next_epoch);
        prop_assert_eq!(tracker.head_seq(), 0);
        prop_assert_eq!(tracker.sync_state(), SyncState::Stale);
        prop_assert_eq!(tracker.snapshot_bytes(), next_snap_payload.as_slice());
        prop_assert_eq!(tracker.state_blake3(), next_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);
        prop_assert!(!tracker.has_retained_deltas());
    }

    #[test]
    fn prop_rejected_envelopes_leave_tracker_state_unchanged(
        epoch in 1_u64..1000_u64,
        head_seq in 2_u64..1000_u64,
        entity_count in 0_u32..500_u32,
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
    ) {
        let cadence = default_cadence();
        let Ok(mut tracker) = RichReplicaTracker::new("room-main".to_owned(), cadence) else {
            return Err(TestCaseError::fail("valid tracker must construct"));
        };

        let Ok(snap) = RichReplicaEnvelope::new(
            "room-main".to_owned(),
            epoch,
            0,
            head_seq,
            true,
            SyncState::Live,
            cadence,
            entity_count,
            payload,
        ) else {
            return Err(TestCaseError::fail("valid snapshot must construct"));
        };
        prop_assert!(tracker.apply_replica(snap).is_ok());

        let saved_epoch = tracker.epoch();
        let saved_head = tracker.head_seq();
        let saved_hash = tracker.state_blake3();
        let saved_entities = tracker.entity_count();
        let saved_deltas = tracker.retained_delta_count();

        // 1. Wrong room_id
        if let Ok(wrong_room) = RichReplicaEnvelope::new(
            "room-other".to_owned(),
            epoch,
            head_seq,
            head_seq.saturating_add(1),
            false,
            SyncState::Live,
            cadence,
            entity_count,
            b"x".to_vec(),
        ) {
            let err = tracker.apply_replica(wrong_room);
            prop_assert!(
                matches!(err, Err(WorldProfileError::RoomMismatch { .. })),
                "expected RoomMismatch"
            );
            if let Err(e) = err {
                prop_assert_eq!(e.code(), "room_mismatch");
                prop_assert!(!e.is_sequence_or_epoch_error());
                prop_assert!(!e.is_asset_cache_error());
            }
        }

        // 2. Epoch regression
        if let Ok(regressed) = RichReplicaEnvelope::new(
            "room-main".to_owned(),
            epoch.saturating_sub(1),
            0,
            head_seq.saturating_add(1),
            true,
            SyncState::Live,
            cadence,
            entity_count,
            b"y".to_vec(),
        ) {
            let err = tracker.apply_replica(regressed);
            prop_assert!(
                matches!(err, Err(WorldProfileError::EpochRegression { .. })),
                "expected EpochRegression"
            );
            if let Err(e) = err {
                prop_assert_eq!(e.code(), "epoch_regression");
                prop_assert!(e.is_sequence_or_epoch_error());
            }
        }

        // 3. Delta epoch jump
        if let Ok(jumped) = RichReplicaEnvelope::new(
            "room-main".to_owned(),
            epoch.saturating_add(1),
            head_seq,
            head_seq.saturating_add(1),
            false,
            SyncState::Live,
            cadence,
            entity_count,
            b"z".to_vec(),
        ) {
            let err = tracker.apply_replica(jumped);
            prop_assert!(
                matches!(err, Err(WorldProfileError::EpochJump { .. })),
                "expected EpochJump"
            );
            if let Err(e) = err {
                prop_assert_eq!(e.code(), "epoch_jump");
                prop_assert!(e.is_sequence_or_epoch_error());
            }
        }

        // 4. Non-contiguous delta base_seq
        if let Ok(gap_delta) = RichReplicaEnvelope::new(
            "room-main".to_owned(),
            epoch,
            head_seq.saturating_add(1),
            head_seq.saturating_add(2),
            false,
            SyncState::Live,
            cadence,
            entity_count,
            b"g".to_vec(),
        ) {
            let err = tracker.apply_replica(gap_delta);
            prop_assert!(matches!(err, Err(WorldProfileError::Sequence(_))));
            if let Err(e) = err {
                prop_assert_eq!(e.code(), "sequence");
                prop_assert!(e.is_sequence_or_epoch_error());
            }
        }

        // 5. Same-epoch snapshot head_seq regression
        if let Ok(old_snap) = RichReplicaEnvelope::new(
            "room-main".to_owned(),
            epoch,
            0,
            head_seq.saturating_sub(1),
            true,
            SyncState::Live,
            cadence,
            entity_count,
            b"o".to_vec(),
        ) {
            let err = tracker.apply_replica(old_snap);
            prop_assert!(matches!(err, Err(WorldProfileError::Sequence(_))));
        }

        prop_assert_eq!(tracker.epoch(), saved_epoch);
        prop_assert_eq!(tracker.head_seq(), saved_head);
        prop_assert_eq!(tracker.state_blake3(), saved_hash);
        prop_assert_eq!(tracker.entity_count(), saved_entities);
        prop_assert_eq!(tracker.retained_delta_count(), saved_deltas);
    }

    #[test]
    fn prop_prefetch_queue_respects_bounds_priority_and_refresh_order(
        ops in proptest::collection::vec((0_u8..32_u8, 0_u8..96_u8, any::<u8>()), 1..=80),
    ) {
        let Ok(mut tracker) = RichReplicaTracker::new("room-prefetch".to_owned(), default_cadence()) else {
            return Err(TestCaseError::fail("valid tracker must construct"));
        };

        let mut max_seen_room_priority: BTreeMap<String, u8> = BTreeMap::new();

        for (room_idx, cab_idx, priority) in ops {
            let room_id = format!("r-{room_idx}");
            let cab_id = format!("c-{cab_idx}");
            let hint = PrefetchHint {
                room_ids: vec![room_id.clone()],
                cabinet_ids: vec![cab_id],
                priority,
            };
            prop_assert!(tracker.enqueue_prefetch(hint).is_ok());

            let entry_max = max_seen_room_priority.entry(room_id).or_insert(0);
            *entry_max = (*entry_max).max(priority);

            prop_assert!(tracker.prefetch_rooms().len() <= MAX_PREFETCH_ROOMS);
            prop_assert!(tracker.prefetch_cabinets().len() <= MAX_PREFETCH_CABINETS);

            let unique_rooms: BTreeSet<&str> = tracker
                .prefetch_rooms()
                .iter()
                .map(|entry| entry.id.as_str())
                .collect();
            prop_assert_eq!(unique_rooms.len(), tracker.prefetch_rooms().len());

            let unique_cabs: BTreeSet<&str> = tracker
                .prefetch_cabinets()
                .iter()
                .map(|entry| entry.id.as_str())
                .collect();
            prop_assert_eq!(unique_cabs.len(), tracker.prefetch_cabinets().len());
        }

        for entry in tracker.prefetch_rooms() {
            if let Some(&seen_max) = max_seen_room_priority.get(&entry.id) {
                prop_assert!(entry.priority <= seen_max);
            }
        }

        tracker.clear_prefetch();
        prop_assert!(tracker.prefetch_rooms().is_empty());
        prop_assert!(tracker.prefetch_cabinets().is_empty());
    }

    #[test]
    fn prop_asset_cache_preserves_immutability_and_capacity_invariants(
        ops in proptest::collection::vec((0_u16..300_u16, any::<u8>(), any::<bool>()), 1..=320),
    ) {
        let Ok(mut tracker) = RichReplicaTracker::new("room-assets".to_owned(), default_cadence()) else {
            return Err(TestCaseError::fail("valid tracker must construct"));
        };

        let mut pinned_immutables: BTreeMap<String, [u8; 32]> = BTreeMap::new();

        for (id_num, byte_tag, immutable) in ops {
            let asset_id = format!("asset-{id_num}");
            let digest = [byte_tag; 32];
            let res = tracker.register_asset(make_asset(&asset_id, digest, immutable));

            if let Some(&expected_digest) = pinned_immutables.get(&asset_id) {
                if !immutable || digest != expected_digest {
                    prop_assert!(matches!(res, Err(WorldProfileError::ImmutableAssetConflict(_))));
                    if let Err(err) = res {
                        prop_assert_eq!(err.code(), "immutable_asset_conflict");
                        prop_assert!(err.is_asset_cache_error());
                        prop_assert!(!err.is_sequence_or_epoch_error());
                    }
                } else {
                    prop_assert!(res.is_ok());
                }
            } else if res.is_ok() && immutable {
                pinned_immutables.insert(asset_id, digest);
            }

            prop_assert!(tracker.asset_count() <= MAX_CACHED_ASSETS);
            prop_assert_eq!(
                tracker.asset_count().saturating_add(tracker.remaining_asset_slots()),
                MAX_CACHED_ASSETS
            );
            prop_assert!(tracker.immutable_asset_count() <= tracker.asset_count());

            for (pinned_id, pinned_digest) in &pinned_immutables {
                prop_assert!(tracker.is_asset_cached(pinned_id));
                if let Some(desc) = tracker.asset(pinned_id) {
                    prop_assert!(desc.immutable);
                    prop_assert_eq!(desc.blake3_digest, *pinned_digest);
                } else {
                    return Err(TestCaseError::fail("immutable asset must never be evicted"));
                }
            }
        }
    }
}

#[test]
fn boundary_asset_cache_full_of_immutables_rejects_new_entry() {
    let tracker_res = RichReplicaTracker::new("room-full".to_owned(), default_cadence());
    assert!(tracker_res.is_ok(), "valid tracker must construct");
    let Ok(mut tracker) = tracker_res else {
        return;
    };

    for idx in 0..MAX_CACHED_ASSETS {
        let id = format!("imm-{idx}");
        let res = tracker.register_asset(make_asset(&id, [0x42; 32], true));
        assert!(res.is_ok());
    }

    assert_eq!(tracker.asset_count(), MAX_CACHED_ASSETS);
    assert_eq!(tracker.immutable_asset_count(), MAX_CACHED_ASSETS);
    assert_eq!(tracker.remaining_asset_slots(), 0);

    // Re-registering an identical immutable entry succeeds idempotently.
    assert!(
        tracker
            .register_asset(make_asset("imm-0", [0x42; 32], true))
            .is_ok()
    );

    // Adding a new entry when every slot is immutable must fail with AssetCacheFull.
    let overflow = tracker.register_asset(make_asset("overflow-new", [0x99; 32], false));
    assert_eq!(overflow, Err(WorldProfileError::AssetCacheFull));
    if let Err(err) = overflow {
        assert_eq!(err.code(), "asset_cache_full");
        assert!(err.is_asset_cache_error());
        assert!(!err.is_sequence_or_epoch_error());
    }
}

#[test]
fn boundary_delta_before_snapshot_and_interpolation_step_extremes() {
    let cadence_60 = default_cadence();
    let tracker_res = RichReplicaTracker::new("room-boundary".to_owned(), cadence_60);
    assert!(tracker_res.is_ok(), "valid tracker must construct");
    let Ok(mut tracker) = tracker_res else {
        return;
    };

    let delta_res = RichReplicaEnvelope::new(
        "room-boundary".to_owned(),
        0,
        0,
        1,
        false,
        SyncState::Live,
        cadence_60,
        1,
        b"early".to_vec(),
    );
    assert!(delta_res.is_ok(), "valid delta must construct");
    let Ok(delta) = delta_res else {
        return;
    };

    let err = tracker.apply_replica(delta);
    assert_eq!(err, Err(WorldProfileError::NoSnapshot));
    if let Err(e) = err {
        assert_eq!(e.code(), "no_snapshot");
        assert!(e.is_sequence_or_epoch_error());
        assert!(!e.is_asset_cache_error());
    }

    let interval_60 = cadence_60.frame_interval_ms();
    assert!(!tracker.should_interpolate_step(f64::NAN));
    assert!(!tracker.should_interpolate_step(-1.0));
    assert!(!tracker.should_interpolate_step(0.0));
    assert!(!tracker.should_interpolate_step(interval_60 - 0.001));
    assert!(tracker.should_interpolate_step(interval_60));
    assert!(tracker.should_interpolate_step(f64::INFINITY));

    let cadence_30 = InterpolationCadence {
        target_hz: 30,
        tick_rate_hz: 30,
        max_extrapolation_ms: 500,
        jitter_buffer_frames: 16,
    };
    let tracker_30_res = RichReplicaTracker::new("room-30hz".to_owned(), cadence_30);
    assert!(tracker_30_res.is_ok(), "valid 30hz tracker must construct");
    let Ok(tracker_30) = tracker_30_res else {
        return;
    };
    let interval_30 = cadence_30.frame_interval_ms();
    assert!(!tracker_30.should_interpolate_step(interval_30 - 0.001));
    assert!(tracker_30.should_interpolate_step(interval_30));
}
