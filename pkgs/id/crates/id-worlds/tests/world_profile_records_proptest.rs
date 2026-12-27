//! Property-based invariant tests for `world_profile` and `world_records`
//! (Wave 19 audit, Refs #20785).

use std::collections::BTreeMap;

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{AssetDescriptor, InterpolationCadence, RichReplicaEnvelope};
use id_worlds::world_profile::{MAX_CACHED_ASSETS, RichReplicaTracker, WorldProfileError};
use id_worlds::world_records::program_publish_facts;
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
        byte_len: 1024,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #[test]
    fn rich_replica_tracker_rejects_delta_before_snapshot_and_room_mismatch(
        other_room in "room-[a-z]{3,8}",
        epoch in 1u64..100,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(other_room != "room-alpha");
        let cadence = valid_cadence(60);
        let mut tracker = match RichReplicaTracker::new("room-alpha".to_owned(), cadence) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("tracker::new failed: {err}"))),
        };
        prop_assert!(!tracker.has_snapshot());
        prop_assert_eq!(tracker.room_id(), "room-alpha");
        prop_assert_eq!(tracker.sync_state(), SyncState::Stale);

        let early_delta = match RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch,
            0,
            1,
            false,
            SyncState::Live,
            cadence,
            1,
            payload.clone(),
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("envelope::new failed: {err}"))),
        };
        prop_assert_eq!(tracker.apply_replica(early_delta), Err(WorldProfileError::NoSnapshot));

        let wrong_room_snap = match RichReplicaEnvelope::new(
            other_room.clone(),
            epoch,
            0,
            1,
            true,
            SyncState::Live,
            cadence,
            2,
            payload,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("wrong room env failed: {err}"))),
        };
        prop_assert_eq!(
            tracker.apply_replica(wrong_room_snap),
            Err(WorldProfileError::RoomMismatch {
                expected: "room-alpha".to_owned(),
                got: other_room,
            })
        );
        prop_assert!(!tracker.has_snapshot());
    }

    #[test]
    fn rich_replica_tracker_rejects_epoch_regression_and_delta_epoch_jump(
        base_epoch in 2u64..100,
        snap_seq in 0u64..100,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let cadence = valid_cadence(60);
        let mut tracker = match RichReplicaTracker::new("room-beta".to_owned(), cadence) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("tracker::new failed: {err}"))),
        };

        let snap = match RichReplicaEnvelope::new(
            "room-beta".to_owned(),
            base_epoch,
            0,
            snap_seq,
            true,
            SyncState::Live,
            cadence,
            3,
            payload.clone(),
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("snap env failed: {err}"))),
        };
        if let Err(err) = tracker.apply_replica(snap) {
            return Err(TestCaseError::fail(format!("apply snap failed: {err}")));
        }

        let regressed = match RichReplicaEnvelope::new(
            "room-beta".to_owned(),
            base_epoch.saturating_sub(1),
            0,
            snap_seq.saturating_add(1),
            true,
            SyncState::Live,
            cadence,
            3,
            payload.clone(),
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("regressed env failed: {err}"))),
        };
        prop_assert_eq!(
            tracker.apply_replica(regressed),
            Err(WorldProfileError::EpochRegression {
                current: base_epoch,
                got: base_epoch.saturating_sub(1),
            })
        );

        let jumped_delta = match RichReplicaEnvelope::new(
            "room-beta".to_owned(),
            base_epoch.saturating_add(1),
            snap_seq,
            snap_seq.saturating_add(1),
            false,
            SyncState::Live,
            cadence,
            3,
            payload,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("jumped env failed: {err}"))),
        };
        prop_assert_eq!(
            tracker.apply_replica(jumped_delta),
            Err(WorldProfileError::EpochJump {
                current: base_epoch,
                got: base_epoch.saturating_add(1),
            })
        );
        prop_assert_eq!(tracker.epoch(), base_epoch);
        prop_assert_eq!(tracker.head_seq(), snap_seq);
    }

    #[test]
    fn rich_replica_tracker_new_epoch_snapshot_resets_head_and_entity_count(
        epoch1 in 1u64..50,
        epoch_delta in 1u64..50,
        seq1 in 10u64..200,
        seq2 in 0u64..200,
        entities1 in 0u32..500,
        entities2 in 0u32..500,
        p1 in prop::collection::vec(any::<u8>(), 1..24),
        p2 in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        let cadence = valid_cadence(60);
        let mut tracker = match RichReplicaTracker::new("room-gamma".to_owned(), cadence) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("tracker::new failed: {err}"))),
        };

        let s1 = match RichReplicaEnvelope::new(
            "room-gamma".to_owned(),
            epoch1,
            0,
            seq1,
            true,
            SyncState::Live,
            cadence,
            entities1,
            p1,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("s1 env failed: {err}"))),
        };
        if let Err(err) = tracker.apply_replica(s1) {
            return Err(TestCaseError::fail(format!("apply s1 failed: {err}")));
        }

        let epoch2 = epoch1.saturating_add(epoch_delta);
        let s2 = match RichReplicaEnvelope::new(
            "room-gamma".to_owned(),
            epoch2,
            0,
            seq2,
            true,
            SyncState::Live,
            cadence,
            entities2,
            p2,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("s2 env failed: {err}"))),
        };
        if let Err(err) = tracker.apply_replica(s2) {
            return Err(TestCaseError::fail(format!("apply s2 failed: {err}")));
        }

        prop_assert!(tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), epoch2);
        prop_assert_eq!(tracker.head_seq(), seq2);
        prop_assert_eq!(tracker.entity_count(), entities2);
    }

    #[test]
    fn rich_replica_tracker_asset_cache_enforces_immutability_and_cap(
        asset_suffix in "[a-z0-9]{2,8}",
        d1 in any::<u8>(),
        d2 in any::<u8>(),
        extra_mutable in 0usize..8,
    ) {
        prop_assume!(d1 != d2);
        let cadence = valid_cadence(60);
        let mut tracker = match RichReplicaTracker::new("room-assets".to_owned(), cadence) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("tracker::new failed: {err}"))),
        };

        let id = format!("asset-{asset_suffix}");
        let immut = make_asset(id.clone(), [d1; 32], true);
        if let Err(err) = tracker.register_asset(immut.clone()) {
            return Err(TestCaseError::fail(format!("register immutable failed: {err}")));
        }
        // Re-registering the exact same immutable descriptor is idempotent.
        prop_assert_eq!(tracker.register_asset(immut), Ok(()));

        // Changing digest or downgrading immutability must fail with ImmutableAssetConflict.
        let conflict_digest = make_asset(id.clone(), [d2; 32], true);
        prop_assert_eq!(
            tracker.register_asset(conflict_digest),
            Err(WorldProfileError::ImmutableAssetConflict(id.clone()))
        );
        let conflict_downgrade = make_asset(id.clone(), [d1; 32], false);
        prop_assert_eq!(
            tracker.register_asset(conflict_downgrade),
            Err(WorldProfileError::ImmutableAssetConflict(id))
        );

        for idx in 0..extra_mutable {
            let m = make_asset(format!("mut-{idx}"), [d2; 32], false);
            if let Err(err) = tracker.register_asset(m) {
                return Err(TestCaseError::fail(format!("register mutable failed: {err}")));
            }
        }
        prop_assert!(tracker.asset_cache().len() <= MAX_CACHED_ASSETS);
        prop_assert_eq!(tracker.asset_cache().len(), 1 + extra_mutable);
    }

    #[test]
    fn rich_replica_tracker_should_interpolate_step_monotonic_in_elapsed_ms(
        // Production validates the interpolation cadence to 30..=60 Hz.
        hz in 30u16..=60,
        small_ms in 0.0f64..1.0f64,
        large_ms in 200.0f64..1000.0f64,
    ) {
        let cadence = valid_cadence(hz);
        let tracker = match RichReplicaTracker::new("room-interp".to_owned(), cadence) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("tracker::new failed: {err}"))),
        };
        prop_assert!(!tracker.should_interpolate_step(-1.0));
        prop_assert!(!tracker.should_interpolate_step(small_ms));
        prop_assert!(tracker.should_interpolate_step(large_ms));
    }

    #[test]
    fn world_records_program_publish_facts_ignores_unrelated_keys(
        keys in prop::collection::vec("[a-z]{3,10}", 0..12),
        val in any::<i64>(),
    ) {
        let mut records = BTreeMap::new();
        for key in keys {
            // Prefix with "custom/" so none match program_publish_state::RECORD_KEY_PREFIX.
            records.insert(format!("custom/{key}"), serde_json::json!(val));
        }
        let facts = match program_publish_facts(&records) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("program_publish_facts failed: {err}"))),
        };
        prop_assert!(facts.is_empty());
    }
}
