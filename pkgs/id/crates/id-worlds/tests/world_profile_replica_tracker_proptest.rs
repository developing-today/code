//! Property-based tests for `id_worlds::world_profile::RichReplicaTracker`
//! snapshot/delta chain transitions, rolling BLAKE3 digest determinism, bounded
//! delta retention, asset cache immutability/eviction, and cadence boundaries
//! (Refs #20785).

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{AssetDescriptor, InterpolationCadence, RichReplicaEnvelope};
use id_worlds::world_profile::{
    MAX_CACHED_ASSETS, MAX_RETAINED_DELTAS, RichReplicaTracker, WorldProfileError,
};
use proptest::prelude::*;

fn valid_cadence(target_hz: u16) -> InterpolationCadence {
    InterpolationCadence {
        target_hz,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

fn make_asset(id: String, digest: [u8; 32], immutable: bool) -> AssetDescriptor {
    AssetDescriptor {
        url: format!("https://cdn.example.com/assets/{id}"),
        asset_id: id,
        blake3_digest: digest,
        byte_len: 512,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #[test]
    fn snapshot_delta_chain_determinism_and_retention_cap(
        epoch in 1_u64..100_u64,
        base_seq in 1_u64..1_000_u64,
        delta_count in 1_usize..140_usize,
        snap_payload in prop::collection::vec(any::<u8>(), 1..24),
        seed_byte in any::<u8>(),
    ) {
        let cadence = valid_cadence(60);
        let mut tracker = RichReplicaTracker::new("room-chain".to_owned(), cadence)
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;

        let snap = RichReplicaEnvelope::new(
            "room-chain".to_owned(),
            epoch,
            0,
            base_seq,
            true,
            SyncState::Live,
            cadence,
            4,
            snap_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("snap envelope failed: {err}")))?;
        let mut expected_hash = snap.payload_blake3;
        tracker
            .apply_replica(snap)
            .map_err(|err| TestCaseError::fail(format!("apply snap failed: {err}")))?;

        prop_assert!(tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), base_seq);
        prop_assert_eq!(tracker.snapshot_bytes(), snap_payload.as_slice());
        prop_assert_eq!(tracker.retained_delta_count(), 0);
        prop_assert!(!tracker.has_retained_deltas());

        let mut seq = base_seq;
        for step in 0..delta_count {
            let step_u8 = u8::try_from(step % 251).unwrap_or(0);
            let delta_payload = vec![seed_byte.wrapping_add(step_u8), step_u8];
            let next_seq = seq.saturating_add(1);
            let delta = RichReplicaEnvelope::new(
                "room-chain".to_owned(),
                epoch,
                seq,
                next_seq,
                false,
                SyncState::Live,
                cadence,
                5,
                delta_payload,
            )
            .map_err(|err| TestCaseError::fail(format!("delta envelope failed: {err}")))?;
            let mut hasher = blake3::Hasher::new();
            hasher.update(&expected_hash);
            hasher.update(&delta.payload_blake3);
            expected_hash = *hasher.finalize().as_bytes();

            tracker
                .apply_replica(delta)
                .map_err(|err| TestCaseError::fail(format!("apply delta failed: {err}")))?;
            seq = next_seq;
        }

        prop_assert_eq!(tracker.head_seq(), seq);
        prop_assert_eq!(tracker.state_blake3(), expected_hash);
        prop_assert_eq!(
            tracker.retained_delta_count(),
            delta_count.min(MAX_RETAINED_DELTAS)
        );
        prop_assert!(tracker.has_retained_deltas());

        // Advancing to a newer epoch snapshot resets retained delta history.
        let next_snap = RichReplicaEnvelope::new(
            "room-chain".to_owned(),
            epoch.saturating_add(1),
            0,
            1,
            true,
            SyncState::Live,
            cadence,
            7,
            vec![seed_byte],
        )
        .map_err(|err| TestCaseError::fail(format!("next snap failed: {err}")))?;
        let next_hash = next_snap.payload_blake3;
        tracker
            .apply_replica(next_snap)
            .map_err(|err| TestCaseError::fail(format!("apply next snap failed: {err}")))?;
        prop_assert_eq!(tracker.epoch(), epoch.saturating_add(1));
        prop_assert_eq!(tracker.head_seq(), 1);
        prop_assert_eq!(tracker.state_blake3(), next_hash);
        prop_assert_eq!(tracker.retained_delta_count(), 0);
    }

    #[test]
    fn epoch_regression_jump_and_non_contiguous_delta_rejected(
        epoch in 2_u64..100_u64,
        head_seq in 5_u64..500_u64,
        gap in 1_u64..20_u64,
        payload in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let cadence = valid_cadence(60);
        let mut tracker = RichReplicaTracker::new("room-seq".to_owned(), cadence)
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;

        let snap = RichReplicaEnvelope::new(
            "room-seq".to_owned(),
            epoch,
            0,
            head_seq,
            true,
            SyncState::Live,
            cadence,
            3,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("snap failed: {err}")))?;
        tracker
            .apply_replica(snap)
            .map_err(|err| TestCaseError::fail(format!("apply snap failed: {err}")))?;

        // Epoch regression on delta.
        let reg_delta = RichReplicaEnvelope::new(
            "room-seq".to_owned(),
            epoch - 1,
            head_seq,
            head_seq + 1,
            false,
            SyncState::Live,
            cadence,
            3,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("reg_delta failed: {err}")))?;
        let reg_err = tracker.apply_replica(reg_delta);
        prop_assert!(matches!(reg_err, Err(WorldProfileError::EpochRegression { .. })), "expected WorldProfileError::EpochRegression");
        if let Err(err) = reg_err {
            prop_assert!(err.is_sequence_or_epoch_error());
            prop_assert!(!err.is_asset_cache_error());
            prop_assert_eq!(err.code(), "epoch_regression");
        }

        // Epoch jump on delta without a baseline snapshot.
        let jump_delta = RichReplicaEnvelope::new(
            "room-seq".to_owned(),
            epoch + 1,
            head_seq,
            head_seq + 1,
            false,
            SyncState::Live,
            cadence,
            3,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("jump_delta failed: {err}")))?;
        let jump_err = tracker.apply_replica(jump_delta);
        prop_assert!(matches!(jump_err, Err(WorldProfileError::EpochJump { .. })), "expected WorldProfileError::EpochJump");
        if let Err(err) = jump_err {
            prop_assert!(err.is_sequence_or_epoch_error());
            prop_assert_eq!(err.code(), "epoch_jump");
        }

        // Non-contiguous delta base_seq.
        let gap_delta = RichReplicaEnvelope::new(
            "room-seq".to_owned(),
            epoch,
            head_seq + gap,
            head_seq + gap + 1,
            false,
            SyncState::Live,
            cadence,
            3,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("gap_delta failed: {err}")))?;
        let gap_err = tracker.apply_replica(gap_delta);
        prop_assert!(matches!(gap_err, Err(WorldProfileError::Sequence(_))));
        if let Err(err) = gap_err {
            prop_assert!(err.is_sequence_or_epoch_error());
            prop_assert_eq!(err.code(), "sequence");
        }

        // Same-epoch snapshot with regressed head_seq.
        let reg_snap = RichReplicaEnvelope::new(
            "room-seq".to_owned(),
            epoch,
            0,
            head_seq - 1,
            true,
            SyncState::Live,
            cadence,
            3,
            payload,
        )
        .map_err(|err| TestCaseError::fail(format!("reg_snap failed: {err}")))?;
        prop_assert!(matches!(
            tracker.apply_replica(reg_snap),
            Err(WorldProfileError::Sequence(_))
        ));
    }

    #[test]
    fn immutable_asset_conflict_and_capacity_accounting(
        asset_suffix in "[a-z0-9]{3,10}",
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(digest_a != digest_b);
        let cadence = valid_cadence(60);
        let mut tracker = RichReplicaTracker::new("room-assets".to_owned(), cadence)
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;

        let id = format!("mesh-{asset_suffix}");
        let immut = make_asset(id.clone(), digest_a, true);
        tracker
            .register_asset(immut.clone())
            .map_err(|err| TestCaseError::fail(format!("register immut failed: {err}")))?;

        prop_assert!(tracker.is_asset_cached(&id));
        prop_assert_eq!(tracker.asset_count(), 1);
        prop_assert_eq!(tracker.immutable_asset_count(), 1);
        prop_assert_eq!(tracker.remaining_asset_slots(), MAX_CACHED_ASSETS - 1);

        // Re-registering identical immutable descriptor is idempotent.
        prop_assert!(tracker.register_asset(immut).is_ok());

        // Downgrading immutable -> mutable must fail with ImmutableAssetConflict.
        let downgrade = make_asset(id.clone(), digest_a, false);
        let down_err = tracker.register_asset(downgrade);
        prop_assert!(matches!(
            down_err,
            Err(WorldProfileError::ImmutableAssetConflict(_))
        ));
        if let Err(err) = down_err {
            prop_assert!(err.is_asset_cache_error());
            prop_assert!(!err.is_sequence_or_epoch_error());
            prop_assert_eq!(err.code(), "immutable_asset_conflict");
        }

        // Changing digest on an immutable asset must fail.
        let mut_digest = make_asset(id, digest_b, true);
        prop_assert!(matches!(
            tracker.register_asset(mut_digest),
            Err(WorldProfileError::ImmutableAssetConflict(_))
        ));
    }

    #[test]
    fn should_interpolate_step_respects_cadence_and_nan(
        target_hz in 30_u16..=60_u16,
        extra_ms in 0.0_f64..100.0_f64,
    ) {
        let cadence = valid_cadence(target_hz);
        let tracker = RichReplicaTracker::new("room-cadence".to_owned(), cadence)
            .map_err(|err| TestCaseError::fail(format!("tracker::new failed: {err}")))?;
        let interval = tracker.interpolation().frame_interval_ms();

        prop_assert!(!tracker.should_interpolate_step(f64::NAN));
        prop_assert!(!tracker.should_interpolate_step(-1.0));
        prop_assert!(!tracker.should_interpolate_step(interval * 0.5));
        prop_assert!(tracker.should_interpolate_step(interval));
        prop_assert!(tracker.should_interpolate_step(interval + extra_ms));
    }
}
