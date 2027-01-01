//! Property-based invariant tests for [`id_worlds::world_profile`].
//!
//! Covers [`MAX_CACHED_ASSETS`], [`MAX_RETAINED_DELTAS`], and
//! [`RichReplicaTracker`] initial state, room-ID preservation, asset-cache
//! accounting, and `should_interpolate_step` monotonicity.

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::InterpolationCadence;
use id_worlds::world_profile::{MAX_CACHED_ASSETS, MAX_RETAINED_DELTAS, RichReplicaTracker};
use proptest::prelude::*;

/// A cadence inside the validated ranges (target 30..=60 Hz, tick > 0,
/// extrapolation <= 500 ms, jitter buffer 1..=16); `InterpolationCadence`
/// has no `Default` impl.
fn valid_cadence() -> InterpolationCadence {
    InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

proptest! {
    #[test]
    fn profile_constants_are_positive(_unit in any::<u8>()) {
        prop_assert!(MAX_CACHED_ASSETS > 0);
        prop_assert!(MAX_RETAINED_DELTAS > 0);
    }

    #[test]
    fn tracker_starts_stale_and_empty_for_valid_room_id(
        suffix in "[a-z0-9]{1,12}",
        lookup in "[a-z0-9_-]{1,12}",
    ) {
        let room_id = format!("room-{suffix}");
        let cadence = valid_cadence();
        let created = RichReplicaTracker::new(room_id.clone(), cadence);
        prop_assert!(created.is_ok());
        if let Ok(tracker) = created {
            prop_assert_eq!(tracker.room_id(), room_id.as_str());
            prop_assert!(!tracker.has_snapshot());
            prop_assert_eq!(tracker.epoch(), 0);
            prop_assert_eq!(tracker.head_seq(), 0);
            prop_assert_eq!(tracker.sync_state(), SyncState::Stale);
            prop_assert_eq!(tracker.entity_count(), 0);
            prop_assert_eq!(tracker.state_blake3(), [0_u8; 32]);
            prop_assert!(tracker.snapshot_bytes().is_empty());
            prop_assert_eq!(tracker.retained_delta_count(), 0);
            prop_assert!(!tracker.has_retained_deltas());
            prop_assert_eq!(tracker.asset_count(), 0);
            prop_assert_eq!(tracker.immutable_asset_count(), 0);
            prop_assert_eq!(tracker.remaining_asset_slots(), MAX_CACHED_ASSETS);
            prop_assert!(!tracker.is_asset_cached(&lookup));
            prop_assert!(tracker.asset(&lookup).is_none());
            prop_assert!(tracker.prefetch_rooms().is_empty());
            prop_assert!(tracker.prefetch_cabinets().is_empty());
            prop_assert!(!tracker.should_interpolate_step(0.0));
        }
    }

    #[test]
    fn tracker_interpolation_step_is_true_at_or_above_interval(
        extra_ms in 0.0_f64..1000.0_f64,
    ) {
        let cadence = valid_cadence();
        let created = RichReplicaTracker::new("room-step".to_owned(), cadence);
        prop_assert!(created.is_ok());
        if let Ok(tracker) = created {
            let interval = cadence.frame_interval_ms();
            prop_assert!(tracker.should_interpolate_step(interval + extra_ms));
        }
    }
}
