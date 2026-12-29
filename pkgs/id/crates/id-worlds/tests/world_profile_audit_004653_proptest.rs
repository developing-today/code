//! Property-based audit tests for `id_worlds::world_profile` (Run 20261228-004653).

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

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
}

fn make_asset(id: &str, digest_byte: u8, immutable: bool) -> AssetDescriptor {
    AssetDescriptor {
        asset_id: id.to_owned(),
        blake3_digest: [digest_byte; 32],
        url: format!("https://cdn.example.com/assets/{id}.bin"),
        byte_len: 512,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn snapshot_and_monotonic_delta_chain_matches_rolling_blake3_and_bounds_retained_deltas(
        room in arb_room_id(),
        epoch in 1_u64..1000,
        base_head in 1_u64..500,
        snap_payload in prop::collection::vec(any::<u8>(), 1..64),
        deltas in prop::collection::vec((1_u64..8, prop::collection::vec(any::<u8>(), 1..32)), 1..20),
    ) {
        let mut tracker = RichReplicaTracker::new(room.clone(), valid_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;
        prop_assert!(!tracker.has_snapshot());
        prop_assert_eq!(tracker.sync_state(), SyncState::Stale);

        let snap = RichReplicaEnvelope::new(
            room.clone(),
            epoch,
            0,
            base_head,
            true,
            SyncState::Live,
            valid_cadence(),
            3,
            snap_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("snapshot envelope failed: {err}")))?;
        let mut expected_hash = snap.payload_blake3;
        tracker
            .apply_replica(snap)
            .map_err(|err| TestCaseError::fail(format!("apply snapshot failed: {err}")))?;

        prop_assert!(tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), base_head);
        prop_assert_eq!(tracker.snapshot_bytes(), snap_payload.as_slice());
        prop_assert_eq!(tracker.state_blake3(), expected_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);

        let mut cur_head = base_head;
        for (idx, (step, payload)) in deltas.iter().enumerate() {
            let next_head = cur_head.saturating_add(*step);
            let env = RichReplicaEnvelope::new(
                room.clone(),
                epoch,
                cur_head,
                next_head,
                false,
                SyncState::Live,
                valid_cadence(),
                4,
                payload.clone(),
            )
            .map_err(|err| TestCaseError::fail(format!("delta envelope failed: {err}")))?;

            let mut hasher = blake3::Hasher::new();
            hasher.update(&expected_hash);
            hasher.update(&env.payload_blake3);
            expected_hash = *hasher.finalize().as_bytes();

            tracker
                .apply_replica(env)
                .map_err(|err| TestCaseError::fail(format!("apply delta failed: {err}")))?;
            cur_head = next_head;

            prop_assert_eq!(tracker.head_seq(), cur_head);
            prop_assert_eq!(tracker.state_blake3(), expected_hash);
            prop_assert_eq!(
                tracker.retained_delta_count(),
                (idx + 1).min(MAX_RETAINED_DELTAS)
            );
        }
    }

    #[test]
    fn delta_rejections_preserve_tracker_state_on_faults(
        room in arb_room_id(),
        epoch in 2_u64..500,
        head in 10_u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut tracker = RichReplicaTracker::new(room.clone(), valid_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;

        // Delta before any snapshot -> NoSnapshot.
        let early_delta = RichReplicaEnvelope::new(
            room.clone(),
            epoch,
            0,
            1,
            false,
            SyncState::Live,
            valid_cadence(),
            1,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("early delta failed: {err}")))?;
        let err_no_snap = tracker.apply_replica(early_delta);
        prop_assert!(matches!(err_no_snap, Err(WorldProfileError::NoSnapshot)));
        if let Err(err) = err_no_snap {
            prop_assert!(err.is_sequence_or_epoch_error());
            prop_assert!(!err.is_asset_cache_error());
        }

        // Apply baseline snapshot.
        let snap = RichReplicaEnvelope::new(
            room.clone(),
            epoch,
            0,
            head,
            true,
            SyncState::Live,
            valid_cadence(),
            2,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("snap failed: {err}")))?;
        tracker
            .apply_replica(snap)
            .map_err(|err| TestCaseError::fail(format!("apply snap failed: {err}")))?;
        let saved_hash = tracker.state_blake3();

        // Epoch regression rejected.
        let regressed = RichReplicaEnvelope::new(
            room.clone(),
            epoch.saturating_sub(1),
            0,
            head.saturating_add(1),
            true,
            SyncState::Live,
            valid_cadence(),
            2,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("regressed env failed: {err}")))?;
        prop_assert!(matches!(
            tracker.apply_replica(regressed),
            Err(WorldProfileError::EpochRegression { .. })
        ), "expected EpochRegression");

        // Delta epoch jump without snapshot rejected.
        let jumped = RichReplicaEnvelope::new(
            room.clone(),
            epoch.saturating_add(1),
            head,
            head.saturating_add(1),
            false,
            SyncState::Live,
            valid_cadence(),
            2,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("jumped env failed: {err}")))?;
        prop_assert!(matches!(
            tracker.apply_replica(jumped),
            Err(WorldProfileError::EpochJump { .. })
        ), "expected EpochJump");

        // Non-contiguous base_seq rejected.
        let gapped = RichReplicaEnvelope::new(
            room.clone(),
            epoch,
            head.saturating_add(1),
            head.saturating_add(2),
            false,
            SyncState::Live,
            valid_cadence(),
            2,
            payload,
        )
        .map_err(|err| TestCaseError::fail(format!("gapped env failed: {err}")))?;
        prop_assert!(matches!(
            tracker.apply_replica(gapped),
            Err(WorldProfileError::Sequence(_))
        ));

        // Tracker state remains untouched after all rejected envelopes.
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), head);
        prop_assert_eq!(tracker.state_blake3(), saved_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);
    }

    #[test]
    fn prefetch_queue_enforces_caps_and_monotonic_priority_on_reenqueue(
        room in arb_room_id(),
        priorities in prop::collection::vec(0_u8..=255, 1..24),
    ) {
        let mut tracker = RichReplicaTracker::new(room, valid_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;

        for (idx, priority) in priorities.iter().enumerate() {
            let hint = PrefetchHint {
                room_ids: vec![format!("room-{idx:02}")],
                cabinet_ids: vec![format!("cab-{idx:02}")],
                priority: *priority,
            };
            tracker
                .enqueue_prefetch(hint)
                .map_err(|err| TestCaseError::fail(format!("enqueue_prefetch failed: {err}")))?;
            prop_assert!(tracker.prefetch_rooms().len() <= MAX_PREFETCH_ROOMS);
            prop_assert!(tracker.prefetch_cabinets().len() <= MAX_PREFETCH_CABINETS);
        }

        // Re-enqueuing an existing room at lower priority preserves its higher priority.
        if let Some(first) = tracker.prefetch_rooms().first().cloned() {
            let lowered = first.priority.saturating_sub(1);
            tracker
                .enqueue_prefetch(PrefetchHint {
                    room_ids: vec![first.id.clone()],
                    cabinet_ids: Vec::new(),
                    priority: lowered,
                })
                .map_err(|err| TestCaseError::fail(format!("re-enqueue failed: {err}")))?;
            let updated = tracker
                .prefetch_rooms()
                .iter()
                .find(|entry| entry.id == first.id);
            prop_assert_eq!(updated.map(|entry| entry.priority), Some(first.priority));
        }

        tracker.clear_prefetch();
        prop_assert!(tracker.prefetch_rooms().is_empty());
        prop_assert!(tracker.prefetch_cabinets().is_empty());
    }

    #[test]
    fn asset_cache_enforces_immutability_and_capacity_accounting(
        room in arb_room_id(),
        digest_a in any::<u8>(),
        digest_b in any::<u8>(),
    ) {
        prop_assume!(digest_a != digest_b);
        let mut tracker = RichReplicaTracker::new(room, valid_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;

        let imm = make_asset("imm-asset", digest_a, true);
        tracker
            .register_asset(imm.clone())
            .map_err(|err| TestCaseError::fail(format!("register immutable failed: {err}")))?;
        prop_assert_eq!(tracker.asset_count(), 1);
        prop_assert_eq!(tracker.immutable_asset_count(), 1);
        prop_assert_eq!(tracker.remaining_asset_slots(), MAX_CACHED_ASSETS - 1);

        // Re-registering identical immutable asset is idempotent.
        tracker
            .register_asset(imm)
            .map_err(|err| TestCaseError::fail(format!("idempotent immutable failed: {err}")))?;

        // Downgrading immutable -> mutable or changing digest must fail.
        let downgraded = make_asset("imm-asset", digest_a, false);
        prop_assert!(matches!(
            tracker.register_asset(downgraded),
            Err(WorldProfileError::ImmutableAssetConflict(_))
        ));
        let mutated = make_asset("imm-asset", digest_b, true);
        prop_assert!(matches!(
            tracker.register_asset(mutated),
            Err(WorldProfileError::ImmutableAssetConflict(_))
        ));

        // Upgrading mutable -> immutable with matching digest succeeds; different digest fails.
        tracker
            .register_asset(make_asset("mut-asset", digest_a, false))
            .map_err(|err| TestCaseError::fail(format!("register mutable failed: {err}")))?;
        prop_assert!(matches!(
            tracker.register_asset(make_asset("mut-asset", digest_b, true)),
            Err(WorldProfileError::ImmutableAssetConflict(_))
        ));
        tracker
            .register_asset(make_asset("mut-asset", digest_a, true))
            .map_err(|err| TestCaseError::fail(format!("upgrade mutable->immutable failed: {err}")))?;
        prop_assert_eq!(tracker.immutable_asset_count(), 2);
    }

    #[test]
    fn should_interpolate_step_respects_frame_interval_and_non_finite_values(
        room in arb_room_id(),
        delta_ms in 0.001_f64..1000.0_f64,
    ) {
        let tracker = RichReplicaTracker::new(room, valid_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;
        let threshold = tracker.interpolation().frame_interval_ms();
        prop_assert!(tracker.should_interpolate_step(threshold));
        prop_assert!(tracker.should_interpolate_step(threshold + delta_ms));
        prop_assert!(!tracker.should_interpolate_step(threshold - delta_ms));
        prop_assert!(!tracker.should_interpolate_step(f64::NAN));
        prop_assert!(!tracker.should_interpolate_step(f64::NEG_INFINITY));
        prop_assert!(tracker.should_interpolate_step(f64::INFINITY));
    }
}
