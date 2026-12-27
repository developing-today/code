//! Property-based tests for `world_profile` error classification and
//! `world_blob_authorization` uniform denial invariants
//! (`id-worlds` audit wave 52, Refs #20785).

use id_worlds::world_blob_authorization::WorldBlobAccessDenied;
use id_worlds::world_profile::{
    MAX_CACHED_ASSETS, MAX_RETAINED_DELTAS, PrefetchEntry, WorldProfileError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_profile_error_classification_and_codes_are_disjoint_and_stable(
        expected in "[a-z][a-z0-9_-]{1,16}",
        got in "[a-z][a-z0-9_-]{1,16}",
        current_epoch in 0u64..10_000,
        got_epoch in 0u64..10_000,
        asset_id in "[a-z][a-z0-9_-]{1,16}",
    ) {
        prop_assert!(MAX_CACHED_ASSETS > 0);
        prop_assert!(MAX_RETAINED_DELTAS > 0);

        let variants = [
            WorldProfileError::RoomMismatch {
                expected: expected.clone(),
                got: got.clone(),
            },
            WorldProfileError::InvalidRoomId(expected),
            WorldProfileError::EpochRegression {
                current: current_epoch,
                got: got_epoch,
            },
            WorldProfileError::EpochJump {
                current: current_epoch,
                got: got_epoch,
            },
            WorldProfileError::Sequence("out_of_order"),
            WorldProfileError::NoSnapshot,
            WorldProfileError::ImmutableAssetConflict(asset_id),
            WorldProfileError::AssetCacheFull,
        ];

        for err in &variants {
            let code = err.code();
            prop_assert!(!code.is_empty());
            prop_assert!(code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            prop_assert!(!(err.is_sequence_or_epoch_error() && err.is_asset_cache_error()));
        }
    }

    #[test]
    fn prefetch_entry_and_blob_access_denied_preserve_uniform_invariants(
        id in "[a-z][a-z0-9_-]{1,20}",
        priority in any::<u8>(),
        order in any::<u64>(),
    ) {
        let entry = PrefetchEntry {
            id,
            priority,
            order,
        };
        let cloned = entry.clone();
        prop_assert_eq!(entry, cloned);

        let denied_a = WorldBlobAccessDenied;
        let denied_b = denied_a;
        prop_assert_eq!(denied_a, denied_b);
        prop_assert_eq!(denied_a.to_string(), "world blob access denied");
    }
}
