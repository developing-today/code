//! Property-based tests for `id_worlds::world_profile` asset cache eviction,
//! immutability conflict guards, prefetch bounds, and error classifiers (#20785).

use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint,
};
use id_worlds::world_profile::{MAX_CACHED_ASSETS, RichReplicaTracker, WorldProfileError};
use proptest::prelude::*;

fn sample_cadence() -> InterpolationCadence {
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn register_asset_accounting_and_oldest_mutable_eviction_at_capacity(
        immutable_count in 0_usize..=16,
        extra_mutables in 1_usize..=8,
        seed_byte in any::<u8>(),
    ) {
        let mut tracker = RichReplicaTracker::new("room-cache-audit".to_owned(), sample_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker init failed: {err}")))?;

        for idx in 0..immutable_count {
            let id = format!("imm-{idx}");
            tracker
                .register_asset(make_asset(&id, seed_byte, true))
                .map_err(|err| TestCaseError::fail(format!("immutable insert {idx} failed: {err}")))?;
        }

        let mutable_slots = MAX_CACHED_ASSETS - immutable_count;
        for idx in 0..mutable_slots {
            let id = format!("mut-{idx}");
            tracker
                .register_asset(make_asset(&id, seed_byte, false))
                .map_err(|err| TestCaseError::fail(format!("mutable insert {idx} failed: {err}")))?;
        }

        prop_assert_eq!(tracker.asset_count(), MAX_CACHED_ASSETS);
        prop_assert_eq!(tracker.immutable_asset_count(), immutable_count);
        prop_assert_eq!(tracker.remaining_asset_slots(), 0);
        prop_assert_eq!(
            tracker.asset_count() + tracker.remaining_asset_slots(),
            MAX_CACHED_ASSETS
        );

        for extra_idx in 0..extra_mutables {
            let new_id = format!("mut-overflow-{extra_idx}");
            tracker
                .register_asset(make_asset(&new_id, seed_byte.wrapping_add(1), false))
                .map_err(|err| TestCaseError::fail(format!("evicting insert {extra_idx} failed: {err}")))?;

            prop_assert_eq!(tracker.asset_count(), MAX_CACHED_ASSETS);
            prop_assert_eq!(tracker.immutable_asset_count(), immutable_count);
            prop_assert_eq!(tracker.remaining_asset_slots(), 0);
            prop_assert!(tracker.is_asset_cached(&new_id));

            // Oldest mutable entries are evicted in insertion order while all immutables stay.
            let evicted_id = format!("mut-{extra_idx}");
            prop_assert!(!tracker.is_asset_cached(&evicted_id));
            for imm_idx in 0..immutable_count {
                let imm_id = format!("imm-{imm_idx}");
                prop_assert!(tracker.is_asset_cached(&imm_id));
            }
        }
    }

    #[test]
    fn full_immutable_cache_rejects_new_entries_and_guards_immutability(
        digest_byte in any::<u8>(),
        probe_idx in 0_usize..MAX_CACHED_ASSETS,
        new_is_immutable in any::<bool>(),
    ) {
        let mut tracker = RichReplicaTracker::new("room-immutable-full".to_owned(), sample_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker init failed: {err}")))?;

        for idx in 0..MAX_CACHED_ASSETS {
            let id = format!("imm-{idx}");
            tracker
                .register_asset(make_asset(&id, digest_byte, true))
                .map_err(|err| TestCaseError::fail(format!("immutable insert {idx} failed: {err}")))?;
        }

        prop_assert_eq!(tracker.asset_count(), MAX_CACHED_ASSETS);
        prop_assert_eq!(tracker.immutable_asset_count(), MAX_CACHED_ASSETS);
        prop_assert_eq!(tracker.remaining_asset_slots(), 0);

        // Inserting any brand-new ID when all 256 slots are immutable must fail with AssetCacheFull.
        let full_err = tracker.register_asset(make_asset("brand-new-asset", digest_byte, new_is_immutable));
        prop_assert!(matches!(full_err, Err(WorldProfileError::AssetCacheFull)));
        if let Err(err) = full_err {
            prop_assert_eq!(err.code(), "asset_cache_full");
            prop_assert!(err.is_asset_cache_error());
            prop_assert!(!err.is_sequence_or_epoch_error());
        }

        let target_id = format!("imm-{probe_idx}");

        // Re-registering the same immutable asset with the same digest is idempotent.
        tracker
            .register_asset(make_asset(&target_id, digest_byte, true))
            .map_err(|err| TestCaseError::fail(format!("idempotent re-register failed: {err}")))?;
        prop_assert_eq!(tracker.asset_count(), MAX_CACHED_ASSETS);

        // Changing the digest of an immutable asset must fail with ImmutableAssetConflict.
        let mutated_digest = digest_byte.wrapping_add(1);
        let digest_err = tracker.register_asset(make_asset(&target_id, mutated_digest, true));
        prop_assert!(matches!(
            digest_err,
            Err(WorldProfileError::ImmutableAssetConflict(ref id)) if id == &target_id
        ));
        if let Err(err) = digest_err {
            prop_assert_eq!(err.code(), "immutable_asset_conflict");
            prop_assert!(err.is_asset_cache_error());
            prop_assert!(!err.is_sequence_or_epoch_error());
        }

        // Downgrading an immutable asset to mutable must also fail with ImmutableAssetConflict.
        let downgrade_err = tracker.register_asset(make_asset(&target_id, digest_byte, false));
        prop_assert!(matches!(
            downgrade_err,
            Err(WorldProfileError::ImmutableAssetConflict(ref id)) if id == &target_id
        ));

        // Original immutable entry must remain intact.
        let retained = tracker
            .asset(&target_id)
            .ok_or_else(|| TestCaseError::fail("expected retained immutable asset"))?;
        prop_assert!(retained.immutable);
        prop_assert_eq!(retained.blake3_digest, [digest_byte; 32]);
    }

    #[test]
    fn prefetch_queue_respects_bounds_priority_monotonicity_and_clear(
        priorities in prop::collection::vec(any::<u8>(), (MAX_PREFETCH_ROOMS + 2)..=(MAX_PREFETCH_ROOMS + 10)),
        bump_low in 0_u8..128,
        bump_high in 128_u8..=255,
    ) {
        let mut tracker = RichReplicaTracker::new("room-prefetch-audit".to_owned(), sample_cadence())
            .map_err(|err| TestCaseError::fail(format!("tracker init failed: {err}")))?;

        for (idx, priority) in priorities.iter().copied().enumerate() {
            let hint = PrefetchHint {
                room_ids: vec![format!("room-{idx}")],
                cabinet_ids: vec![format!("cab-{idx}")],
                priority,
            };
            tracker
                .enqueue_prefetch(hint)
                .map_err(|err| TestCaseError::fail(format!("enqueue_prefetch {idx} failed: {err}")))?;

            prop_assert!(tracker.prefetch_rooms().len() <= MAX_PREFETCH_ROOMS);
            prop_assert!(tracker.prefetch_cabinets().len() <= MAX_PREFETCH_CABINETS);
        }

        // Verify priority upgrade is monotonic and never downgraded by a lower-priority hint.
        tracker.clear_prefetch();
        prop_assert!(tracker.prefetch_rooms().is_empty());
        prop_assert!(tracker.prefetch_cabinets().is_empty());

        tracker
            .enqueue_prefetch(PrefetchHint {
                room_ids: vec!["room-focus".to_owned()],
                cabinet_ids: vec!["cab-focus".to_owned()],
                priority: bump_high,
            })
            .map_err(|err| TestCaseError::fail(format!("high priority enqueue failed: {err}")))?;
        tracker
            .enqueue_prefetch(PrefetchHint {
                room_ids: vec!["room-focus".to_owned()],
                cabinet_ids: vec!["cab-focus".to_owned()],
                priority: bump_low,
            })
            .map_err(|err| TestCaseError::fail(format!("low priority re-enqueue failed: {err}")))?;

        prop_assert_eq!(tracker.prefetch_rooms().len(), 1);
        prop_assert_eq!(tracker.prefetch_rooms()[0].priority, bump_high);
        prop_assert_eq!(tracker.prefetch_cabinets().len(), 1);
        prop_assert_eq!(tracker.prefetch_cabinets()[0].priority, bump_high);
    }

    #[test]
    fn error_codes_and_classifier_flags_are_disjoint_and_stable(
        expected_room in "[a-z0-9-]{3,16}",
        got_room in "[a-z0-9-]{3,16}",
        epoch in 1_u64..10_000,
    ) {
        let cases = [
            (
                WorldProfileError::RoomMismatch {
                    expected: expected_room,
                    got: got_room.clone(),
                },
                "room_mismatch",
                false,
                false,
            ),
            (
                WorldProfileError::InvalidRoomId(got_room),
                "invalid_room_id",
                false,
                false,
            ),
            (
                WorldProfileError::EpochRegression {
                    current: epoch,
                    got: epoch - 1,
                },
                "epoch_regression",
                true,
                false,
            ),
            (
                WorldProfileError::EpochJump {
                    current: epoch,
                    got: epoch + 2,
                },
                "epoch_jump",
                true,
                false,
            ),
            (
                WorldProfileError::Sequence("gap"),
                "sequence_error",
                true,
                false,
            ),
            (
                WorldProfileError::NoSnapshot,
                "no_snapshot",
                true,
                false,
            ),
            (
                WorldProfileError::ImmutableAssetConflict("asset-1".to_owned()),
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

        for (err, expected_code, expected_seq_epoch, expected_cache) in cases {
            prop_assert_eq!(err.code(), expected_code);
            prop_assert_eq!(err.is_sequence_or_epoch_error(), expected_seq_epoch);
            prop_assert_eq!(err.is_asset_cache_error(), expected_cache);
            prop_assert!(!(err.is_sequence_or_epoch_error() && err.is_asset_cache_error()));
        }
    }
}
