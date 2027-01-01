//! Property-based tests for [`id_worlds::world_profile`]
//! (audited in Wave 97, Refs #20785).

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, PrefetchHint, RichReplicaEnvelope,
};
use id_worlds::world_profile::{MAX_CACHED_ASSETS, RichReplicaTracker, WorldProfileError};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn room_id_strategy() -> impl Strategy<Value = String> {
    "room-[a-z0-9]{2,12}"
}

fn asset_id_strategy() -> impl Strategy<Value = String> {
    "asset-[a-z0-9]{2,12}"
}

fn default_cadence() -> InterpolationCadence {
    InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

fn make_asset(id: &str, digest_byte: u8, byte_len: u64, immutable: bool) -> AssetDescriptor {
    AssetDescriptor {
        asset_id: id.to_owned(),
        blake3_digest: [digest_byte; 32],
        url: format!("https://cdn.example.com/assets/{id}.bin"),
        byte_len,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #[test]
    fn tracker_rejects_delta_before_snapshot_and_applies_valid_snapshot_then_delta(
        room_id in room_id_strategy(),
        epoch in 1_u64..1_000_u64,
        snap_seq in 1_u64..10_000_u64,
        entity_count in 0_u32..500_u32,
        snap_payload in prop::collection::vec(any::<u8>(), 1..64),
        delta_payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let mut tracker = RichReplicaTracker::new(room_id.clone(), default_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker new failed: {err}")))?;
        prop_assert_eq!(tracker.room_id(), room_id.as_str());
        prop_assert!(!tracker.has_snapshot());
        prop_assert_eq!(tracker.remaining_asset_slots(), MAX_CACHED_ASSETS);

        // Delta before any snapshot must fail with NoSnapshot.
        let early_delta = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            snap_seq,
            false,
            SyncState::Live,
            default_cadence(),
            entity_count,
            delta_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("envelope new failed: {err}")))?;
        let err = tracker.apply_replica(early_delta);
        prop_assert!(matches!(err, Err(WorldProfileError::NoSnapshot)));

        // Snapshot succeeds and updates tracker state.
        let snap = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            snap_seq,
            true,
            SyncState::Live,
            default_cadence(),
            entity_count,
            snap_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("snapshot envelope failed: {err}")))?;
        tracker
            .apply_replica(snap)
            .map_err(|err| TestCaseError::fail(format!("apply snapshot failed: {err}")))?;
        prop_assert!(tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), snap_seq);
        prop_assert_eq!(tracker.entity_count(), entity_count);
        prop_assert_eq!(tracker.snapshot_bytes(), snap_payload.as_slice());
        prop_assert!(!tracker.has_retained_deltas());

        // Subsequent contiguous delta advances head_seq and retains 1 delta.
        let next_seq = snap_seq.saturating_add(1);
        let delta = RichReplicaEnvelope::new(
            room_id,
            epoch,
            snap_seq,
            next_seq,
            false,
            SyncState::Live,
            default_cadence(),
            entity_count,
            delta_payload,
        )
        .map_err(|err| TestCaseError::fail(format!("delta envelope failed: {err}")))?;
        tracker
            .apply_replica(delta)
            .map_err(|err| TestCaseError::fail(format!("apply delta failed: {err}")))?;
        prop_assert_eq!(tracker.head_seq(), next_seq);
        prop_assert!(tracker.has_retained_deltas());
        prop_assert_eq!(tracker.retained_delta_count(), 1);
    }

    #[test]
    fn tracker_rejects_room_mismatch_and_epoch_regression(
        room_a in room_id_strategy(),
        room_b in room_id_strategy(),
        epoch in 2_u64..1_000_u64,
        seq in 1_u64..10_000_u64,
    ) {
        prop_assume!(room_a != room_b);
        let mut tracker = RichReplicaTracker::new(room_a.clone(), default_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker new failed: {err}")))?;

        let wrong_room = RichReplicaEnvelope::new(
            room_b.clone(),
            epoch,
            0,
            seq,
            true,
            SyncState::Live,
            default_cadence(),
            1,
            b"snap".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("wrong room envelope failed: {err}")))?;
        prop_assert!(matches!(
            tracker.apply_replica(wrong_room),
            Err(WorldProfileError::RoomMismatch { ref expected, ref got })
                if expected == &room_a && got == &room_b
        ), "assertion failed");

        let good_snap = RichReplicaEnvelope::new(
            room_a.clone(),
            epoch,
            0,
            seq,
            true,
            SyncState::Live,
            default_cadence(),
            1,
            b"snap".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("good snap failed: {err}")))?;
        tracker
            .apply_replica(good_snap)
            .map_err(|err| TestCaseError::fail(format!("apply good snap failed: {err}")))?;

        let lower_epoch = epoch.saturating_sub(1);
        let regressed = RichReplicaEnvelope::new(
            room_a,
            lower_epoch,
            0,
            seq.saturating_add(1),
            true,
            SyncState::Live,
            default_cadence(),
            1,
            b"old".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("regressed envelope failed: {err}")))?;
        let res = tracker.apply_replica(regressed);
        if let Err(err) = res {
            prop_assert!(err.is_sequence_or_epoch_error());
            prop_assert!(!err.is_asset_cache_error());
            prop_assert!(matches!(
                err,
                WorldProfileError::EpochRegression { current, got }
                    if current == epoch && got == lower_epoch
            ), "assertion failed");
        } else {
            return Err(TestCaseError::fail("epoch regression unexpectedly succeeded"));
        }
    }

    #[test]
    fn asset_cache_enforces_immutable_conflict_and_slot_accounting_and_prefetch_clear(
        room_id in room_id_strategy(),
        imm_id in asset_id_strategy(),
        mut_id in asset_id_strategy(),
        digest_a in 1_u8..=120_u8,
        digest_b in 121_u8..=250_u8,
        priority in any::<u8>(),
    ) {
        prop_assume!(imm_id != mut_id);
        let mut tracker = RichReplicaTracker::new(room_id, default_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker new failed: {err}")))?;

        tracker
            .register_asset(make_asset(&imm_id, digest_a, 512, true))
            .map_err(|err| TestCaseError::fail(format!("register immutable failed: {err}")))?;
        tracker
            .register_asset(make_asset(&mut_id, digest_a, 1024, false))
            .map_err(|err| TestCaseError::fail(format!("register mutable failed: {err}")))?;

        prop_assert_eq!(tracker.asset_count(), 2);
        prop_assert_eq!(tracker.immutable_asset_count(), 1);
        prop_assert_eq!(tracker.remaining_asset_slots(), MAX_CACHED_ASSETS - 2);
        prop_assert!(tracker.is_asset_cached(&imm_id));
        prop_assert!(tracker.is_asset_cached(&mut_id));

        // Conflicting digest for an immutable asset must fail with ImmutableAssetConflict.
        let conflict = tracker.register_asset(make_asset(&imm_id, digest_b, 512, true));
        if let Err(err) = conflict {
            prop_assert!(err.is_asset_cache_error());
            prop_assert!(matches!(
                err,
                WorldProfileError::ImmutableAssetConflict(ref id) if id == &imm_id
            ));
        } else {
            return Err(TestCaseError::fail("immutable asset overwrite unexpectedly succeeded"));
        }

        // Prefetch enqueue and clear invariants.
        tracker
            .enqueue_prefetch(PrefetchHint {
                room_ids: vec!["room-next".to_owned()],
                cabinet_ids: vec!["cab-next".to_owned()],
                priority,
            })
            .map_err(|err| TestCaseError::fail(format!("enqueue_prefetch failed: {err}")))?;
        prop_assert_eq!(tracker.prefetch_rooms().len(), 1);
        prop_assert_eq!(tracker.prefetch_cabinets().len(), 1);
        tracker.clear_prefetch();
        prop_assert!(tracker.prefetch_rooms().is_empty());
        prop_assert!(tracker.prefetch_cabinets().is_empty());
    }
}
