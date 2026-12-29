//! Property-based audit tests for [`id_sync::rich_profile`] (run 20261229-171544).
//!
//! Covers `InterpolationCadence` 30..=60 Hz / extrapolation / jitter-buffer
//! validation and `frame_interval_ms`; `RichReplicaEnvelope::new` BLAKE3 digest
//! binding, sequence monotonicity, and tamper rejection; `PrefetchHint` count
//! and uniqueness limits; and `AssetDescriptor` HTTPS-only and byte-bound checks.
//!
//! Refs #27689, #4406.

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichReplicaEnvelope,
};
use proptest::prelude::*;

fn sync_state_strategy() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

proptest! {
    #[test]
    fn interpolation_cadence_validation_matches_bounds(
        target_hz in 0u16..=120u16,
        tick_rate_hz in 0u16..=120u16,
        max_extrapolation_ms in 0u16..=1000u16,
        jitter_buffer_frames in 0u8..=32u8,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        let expected_ok = (RICH_MIN_HZ..=RICH_MAX_HZ).contains(&target_hz)
            && tick_rate_hz > 0
            && max_extrapolation_ms <= MAX_EXTRAPOLATION_MS
            && jitter_buffer_frames >= 1
            && jitter_buffer_frames <= MAX_JITTER_BUFFER_FRAMES;

        prop_assert_eq!(cadence.validate().is_ok(), expected_ok);
        if expected_ok {
            let interval = cadence.frame_interval_ms();
            prop_assert!(interval.is_finite() && interval > 0.0);
            prop_assert!(interval >= 1000.0 / f64::from(RICH_MAX_HZ) - 1e-9);
            prop_assert!(interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-9);
        }
    }

    #[test]
    fn rich_replica_envelope_binds_blake3_and_enforces_seq_order(
        room_id in "[a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        base_seq in 0u64..=100_000u64,
        seq_delta in 0u64..=100_000u64,
        is_snapshot in any::<bool>(),
        sync_state in sync_state_strategy(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 30,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 4,
        };
        let head_seq = base_seq + seq_delta;
        let mut env = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("valid envelope rejected: {err}")))?;

        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        prop_assert!(env.validate().is_ok());

        // Flipping a payload byte invalidates the BLAKE3 binding.
        env.payload[0] ^= 0xFF;
        prop_assert!(env.validate().is_err());

        // Reversing head_seq < base_seq fails validation.
        if seq_delta > 0 {
            let reversed = RichReplicaEnvelope::new(
                room_id,
                epoch,
                head_seq,
                base_seq,
                is_snapshot,
                sync_state,
                cadence,
                entity_count,
                payload,
            );
            prop_assert!(reversed.is_err());
        }
    }

    #[test]
    fn prefetch_hint_enforces_uniqueness_and_bounds(
        rooms in prop::collection::btree_set("[a-z0-9_-]{1,12}", 0..=MAX_PREFETCH_ROOMS),
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = rooms.into_iter().collect();
        let hint = PrefetchHint {
            room_ids: room_ids.clone(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        // Duplicating any room id must fail validation.
        if let Some(first) = room_ids.first().cloned() {
            let mut dup_rooms = room_ids;
            dup_rooms.push(first);
            let dup_hint = PrefetchHint {
                room_ids: dup_rooms,
                cabinet_ids: Vec::new(),
                priority,
            };
            prop_assert!(dup_hint.validate().is_err());
        }
    }

    #[test]
    fn asset_descriptor_enforces_https_and_byte_len_bounds(
        asset_id in "[a-z0-9_-]{1,24}",
        digest in any::<[u8; 32]>(),
        host in "[a-z0-9]{1,12}\\.example\\.net",
        byte_len in 1u64..=MAX_ASSET_BYTES,
        immutable in any::<bool>(),
    ) {
        let valid = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://{host}/assets/{asset_id}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        };
        prop_assert!(valid.validate().is_ok());

        // Plain HTTP is rejected.
        let mut http_desc = valid.clone();
        http_desc.url = format!("http://{host}/assets/{asset_id}.bin");
        prop_assert!(http_desc.validate().is_err());

        // Zero byte_len is rejected.
        let mut zero_len = valid.clone();
        zero_len.byte_len = 0;
        prop_assert!(zero_len.validate().is_err());

        // Exceeding MAX_ASSET_BYTES is rejected.
        let mut too_big = valid;
        too_big.byte_len = MAX_ASSET_BYTES + 1;
        prop_assert!(too_big.validate().is_err());
    }
}
