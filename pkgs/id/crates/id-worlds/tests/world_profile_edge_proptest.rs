//! Edge-case property-based tests for `id_worlds::world_profile` (Refs #20785).

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint,
    RichProfileError, RichReplicaEnvelope,
};
use id_worlds::world_profile::{
    MAX_CACHED_ASSETS, RichReplicaTracker, WorldProfileError,
};
use proptest::prelude::*;

fn valid_cadence(target_hz: u16) -> InterpolationCadence {
    InterpolationCadence {
        target_hz,
        tick_rate_hz: target_hz,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

fn make_asset(id: &str, digest_byte: u8, immutable: bool) -> AssetDescriptor {
    AssetDescriptor {
        asset_id: id.to_owned(),
        blake3_digest: [digest_byte; 32],
        url: format!("https://cdn.example.com/assets/{id}.bin"),
        byte_len: 2048,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Re-applying a snapshot at the exact same `(epoch, head_seq)` is accepted,
    /// replaces `snapshot_bytes` and `state_blake3`, updates `entity_count` and
    /// `sync_state`, and clears retained deltas.
    #[test]
    fn prop_same_epoch_equal_seq_snapshot_replaces_state_and_clears_deltas(
        epoch in 1_u64..100,
        head_seq in 1_u64..500,
        first_payload in prop::collection::vec(any::<u8>(), 1..=32),
        delta_payload in prop::collection::vec(any::<u8>(), 1..=32),
        replacement_payload in prop::collection::vec(any::<u8>(), 1..=32),
        entities_after in 0_u32..500,
    ) {
        let room_id = "room-equal-seq".to_owned();
        let cadence = valid_cadence(60);
        let mut tracker = RichReplicaTracker::new(room_id.clone(), cadence)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let snap1 = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            head_seq,
            true,
            SyncState::Stale,
            cadence,
            1,
            first_payload,
        )
        .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        tracker
            .apply_replica(snap1)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        // Advance one delta so head_seq becomes head_seq + 1 and retained_delta_count == 1.
        let next_seq = head_seq.saturating_add(1);
        let delta = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            head_seq,
            next_seq,
            false,
            SyncState::Live,
            cadence,
            2,
            delta_payload,
        )
        .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        tracker
            .apply_replica(delta)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(tracker.retained_delta_count(), 1);
        prop_assert!(tracker.has_retained_deltas());

        // Replacement snapshot at the exact same (epoch, next_seq) succeeds and resets deltas.
        let snap2 = RichReplicaEnvelope::new(
            room_id,
            epoch,
            0,
            next_seq,
            true,
            SyncState::Live,
            cadence,
            entities_after,
            replacement_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let expected_hash = snap2.payload_blake3;
        tracker
            .apply_replica(snap2)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), next_seq);
        prop_assert_eq!(tracker.entity_count(), entities_after);
        prop_assert_eq!(tracker.sync_state(), SyncState::Live);
        prop_assert_eq!(tracker.snapshot_bytes(), replacement_payload.as_slice());
        prop_assert_eq!(tracker.state_blake3(), expected_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);
        prop_assert!(!tracker.has_retained_deltas());
    }

    /// Re-enqueueing an existing prefetch target with a lower priority preserves
    /// the higher priority while advancing its insertion order; when full of
    /// higher-priority entries, lower-priority newcomers are dropped cleanly.
    #[test]
    fn prop_prefetch_priority_ratchet_and_capacity_floor_eviction(
        high_prio in 50_u8..=200,
        low_prio in 0_u8..50,
    ) {
        let mut tracker = RichReplicaTracker::new("room-prefetch".to_owned(), valid_cadence(60))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        // Fill room and cabinet prefetch queues to capacity with high_prio.
        for idx in 0..MAX_PREFETCH_ROOMS {
            tracker
                .enqueue_prefetch(PrefetchHint {
                    room_ids: vec![format!("room-hi-{idx}")],
                    cabinet_ids: Vec::new(),
                    priority: high_prio,
                })
                .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        }
        for idx in 0..MAX_PREFETCH_CABINETS {
            tracker
                .enqueue_prefetch(PrefetchHint {
                    room_ids: Vec::new(),
                    cabinet_ids: vec![format!("cab-hi-{idx}")],
                    priority: high_prio,
                })
                .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        }
        prop_assert_eq!(tracker.prefetch_rooms().len(), MAX_PREFETCH_ROOMS);
        prop_assert_eq!(tracker.prefetch_cabinets().len(), MAX_PREFETCH_CABINETS);

        // Re-enqueue existing room-hi-0 at low_prio: priority ratchets (stays high_prio), order advances.
        let order_before = tracker
            .prefetch_rooms()
            .iter()
            .find(|entry| entry.id == "room-hi-0")
            .map(|entry| entry.order);
        tracker
            .enqueue_prefetch(PrefetchHint {
                room_ids: vec!["room-hi-0".to_owned()],
                cabinet_ids: Vec::new(),
                priority: low_prio,
            })
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let refreshed = tracker
            .prefetch_rooms()
            .iter()
            .find(|entry| entry.id == "room-hi-0");
        prop_assert!(refreshed.is_some());
        if let (Some(before), Some(after)) = (order_before, refreshed) {
            prop_assert_eq!(after.priority, high_prio);
            prop_assert!(after.order > before);
        }

        // New low_prio room & cabinet are dropped because queues are full of high_prio items.
        tracker
            .enqueue_prefetch(PrefetchHint {
                room_ids: vec!["room-low-new".to_owned()],
                cabinet_ids: vec!["cab-low-new".to_owned()],
                priority: low_prio,
            })
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(tracker.prefetch_rooms().len(), MAX_PREFETCH_ROOMS);
        prop_assert_eq!(tracker.prefetch_cabinets().len(), MAX_PREFETCH_CABINETS);
        prop_assert!(
            tracker
                .prefetch_rooms()
                .iter()
                .all(|entry| entry.id != "room-low-new")
        );
        prop_assert!(
            tracker
                .prefetch_cabinets()
                .iter()
                .all(|entry| entry.id != "cab-low-new")
        );
    }

    /// Mutable -> immutable upgrade succeeds with matching digest and fails with
    /// `ImmutableAssetConflict` on digest mismatch; immutable -> mutable fails;
    /// at full immutable capacity, re-registering an existing immutable ID is
    /// idempotent while any new ID fails with `AssetCacheFull`.
    #[test]
    fn prop_asset_immutability_upgrade_conflict_and_full_cache_idempotency(
        digest_a in any::<u8>(),
        digest_b in any::<u8>(),
    ) {
        prop_assume!(digest_a != digest_b);
        let mut tracker = RichReplicaTracker::new("room-assets".to_owned(), valid_cadence(60))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        // Mutable asset can be updated with a different digest while still mutable.
        tracker
            .register_asset(make_asset("asset-0", digest_a, false))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        // Upgrading mutable -> immutable with a DIFFERENT digest is rejected.
        prop_assert_eq!(
            tracker.register_asset(make_asset("asset-0", digest_b, true)),
            Err(WorldProfileError::ImmutableAssetConflict("asset-0".to_owned()))
        );
        // Upgrading mutable -> immutable with the SAME digest succeeds.
        tracker
            .register_asset(make_asset("asset-0", digest_a, true))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(tracker.immutable_asset_count(), 1);

        // Downgrading immutable -> mutable is rejected even with the same digest.
        prop_assert_eq!(
            tracker.register_asset(make_asset("asset-0", digest_a, false)),
            Err(WorldProfileError::ImmutableAssetConflict("asset-0".to_owned()))
        );

        // Fill remaining slots with immutable assets.
        for idx in 1..MAX_CACHED_ASSETS {
            tracker
                .register_asset(make_asset(&format!("asset-{idx}"), digest_a, true))
                .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        }
        prop_assert_eq!(tracker.asset_count(), MAX_CACHED_ASSETS);
        prop_assert_eq!(tracker.immutable_asset_count(), MAX_CACHED_ASSETS);
        prop_assert_eq!(tracker.remaining_asset_slots(), 0);

        // Re-registering an existing immutable ID with matching digest succeeds at capacity.
        prop_assert!(
            tracker
                .register_asset(make_asset("asset-0", digest_a, true))
                .is_ok()
        );
        // Inserting any brand-new ID fails with AssetCacheFull.
        prop_assert_eq!(
            tracker.register_asset(make_asset("asset-overflow", digest_a, false)),
            Err(WorldProfileError::AssetCacheFull)
        );
    }

    /// `should_interpolate_step` handles cadence boundaries, negative values,
    /// `f64::NAN`, and `f64::INFINITY`, and `WorldProfileError` classifiers
    /// partition every variant cleanly.
    #[test]
    fn prop_should_interpolate_step_and_error_classifiers_cover_boundaries(
        target_hz in 30_u16..=60,
        neg_ms in -1000.0_f64..-0.001_f64,
    ) {
        let cadence = valid_cadence(target_hz);
        let tracker = RichReplicaTracker::new("room-cadence".to_owned(), cadence)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let interval = cadence.frame_interval_ms();

        prop_assert!(!tracker.should_interpolate_step(0.0));
        prop_assert!(!tracker.should_interpolate_step(neg_ms));
        prop_assert!(!tracker.should_interpolate_step(f64::NAN));
        prop_assert!(tracker.should_interpolate_step(interval));
        prop_assert!(tracker.should_interpolate_step(f64::INFINITY));

        let all_errors = [
            (
                WorldProfileError::Rich(RichProfileError::InvalidReplica("bad".to_owned())),
                "rich_profile",
                false,
                false,
            ),
            (
                WorldProfileError::RoomMismatch {
                    expected: "a".to_owned(),
                    got: "b".to_owned(),
                },
                "room_mismatch",
                false,
                false,
            ),
            (
                WorldProfileError::InvalidRoomId("bad".to_owned()),
                "invalid_room_id",
                false,
                false,
            ),
            (
                WorldProfileError::EpochRegression { current: 2, got: 1 },
                "epoch_regression",
                true,
                false,
            ),
            (
                WorldProfileError::EpochJump { current: 1, got: 2 },
                "epoch_jump",
                true,
                false,
            ),
            (WorldProfileError::Sequence("gap"), "sequence", true, false),
            (WorldProfileError::NoSnapshot, "no_snapshot", true, false),
            (
                WorldProfileError::ImmutableAssetConflict("a".to_owned()),
                "immutable_asset_conflict",
                false,
                true,
            ),
            (
                WorldProfileError::AssetCacheFull,
                "asset_cache_full",
                false,
                true,
            ),
        ];

        for (err, expected_code, expect_seq, expect_cache) in all_errors {
            prop_assert_eq!(err.code(), expected_code);
            prop_assert_eq!(err.is_sequence_or_epoch_error(), expect_seq);
            prop_assert_eq!(err.is_asset_cache_error(), expect_cache);
        }
    }
}
