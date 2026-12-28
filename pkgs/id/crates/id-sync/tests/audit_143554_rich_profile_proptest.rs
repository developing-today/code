//! Property-based tests for `id_sync::rich_profile` (Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichProfileError, RichReplicaEnvelope,
};
use proptest::prelude::*;

fn first_valid_sync_state() -> SyncState {
    (0u8..=u8::MAX)
        .find_map(SyncState::from_wire)
        .expect("at least one valid SyncState wire value")
}

proptest! {
    #[test]
    fn interpolation_cadence_validate_matches_contract_bounds(
        target_hz in 0u16..=100,
        tick_rate_hz in 0u16..=120,
        max_extrapolation_ms in 0u16..=800,
        jitter_buffer_frames in 0u8..=32,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        let valid = (RICH_MIN_HZ..=RICH_MAX_HZ).contains(&target_hz)
            && tick_rate_hz > 0
            && max_extrapolation_ms <= MAX_EXTRAPOLATION_MS
            && jitter_buffer_frames > 0
            && jitter_buffer_frames <= MAX_JITTER_BUFFER_FRAMES;

        if valid {
            prop_assert_eq!(cadence.validate(), Ok(()));
            let interval = cadence.frame_interval_ms();
            prop_assert!(interval > 0.0 && interval.is_finite());
        } else {
            prop_assert!(matches!(
                cadence.validate(),
                Err(RichProfileError::InvalidCadence(_))
            ));
        }
    }

    #[test]
    fn rich_replica_envelope_enforces_seq_order_and_blake3_integrity(
        room_suffix in "[a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        base_seq in 0u64..=10_000,
        head_seq in 0u64..=10_000,
        is_snapshot in any::<bool>(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        let cadence = InterpolationCadence {
            target_hz: RICH_MAX_HZ,
            tick_rate_hz: 60,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        let sync_state = first_valid_sync_state();
        let room_id = format!("room-{room_suffix}");

        let res = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload,
        );

        if head_seq < base_seq {
            prop_assert!(matches!(res, Err(RichProfileError::InvalidReplica(_))));
        } else {
            let mut env = res.unwrap();
            prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
            prop_assert_eq!(env.validate(), Ok(()));

            let msg = RichMessage::Replica(env.clone());
            prop_assert_eq!(msg.validate(), Ok(()));
            let json = serde_json::to_string(&msg).unwrap();
            let decoded: RichMessage = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, msg);

            // Tampering with payload breaks BLAKE3 integrity check.
            env.payload[0] ^= 0xFF;
            prop_assert!(matches!(
                env.validate(),
                Err(RichProfileError::InvalidReplica(_))
            ));
        }
    }

    #[test]
    fn prefetch_hint_and_asset_descriptor_reject_oversized_bounds(
        extra_rooms in 1usize..=8,
        extra_bytes in 1u64..=1_024,
        priority in any::<u8>(),
    ) {
        let rooms: Vec<String> = (0..(MAX_PREFETCH_ROOMS + extra_rooms))
            .map(|i| format!("room-{i}"))
            .collect();
        let hint = PrefetchHint {
            room_ids: rooms,
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        let asset = AssetDescriptor {
            asset_id: "asset-1".to_owned(),
            blake3_digest: [0x11u8; 32],
            url: "https://cdn.example.com/assets/1.bin".to_owned(),
            byte_len: MAX_ASSET_BYTES + extra_bytes,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(matches!(
            asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));
    }
}
