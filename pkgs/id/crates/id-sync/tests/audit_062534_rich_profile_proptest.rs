//! Property-based tests for `id_sync::rich_profile`.
//!
//! Covers `InterpolationCadence` bounds and frame interval, `RichReplicaEnvelope`
//! BLAKE3 digest and sequence/sync-state invariants, `PrefetchHint` uniqueness and
//! cardinality bounds, and `AssetDescriptor` strict HTTPS and size enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichProfileError, RichReplicaEnvelope,
};
use proptest::prelude::*;

fn sync_state_strategy() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn valid_cadence_strategy() -> impl Strategy<Value = InterpolationCadence> {
    (
        RICH_MIN_HZ..=RICH_MAX_HZ,
        1u16..=240u16,
        0u16..=MAX_EXTRAPOLATION_MS,
        1u8..=MAX_JITTER_BUFFER_FRAMES,
    )
        .prop_map(
            |(target_hz, tick_rate_hz, max_extrapolation_ms, jitter_buffer_frames)| {
                InterpolationCadence {
                    target_hz,
                    tick_rate_hz,
                    max_extrapolation_ms,
                    jitter_buffer_frames,
                }
            },
        )
}

fn valid_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

proptest! {
    #[test]
    fn interpolation_cadence_bounds_and_frame_interval(
        cadence in valid_cadence_strategy(),
        bad_hz in prop_oneof![0u16..RICH_MIN_HZ, (RICH_MAX_HZ + 1)..=500u16],
        extra_extrap in 1u16..=500u16,
    ) {
        prop_assert!(cadence.validate().is_ok());

        let interval = cadence.frame_interval_ms();
        let min_ms = 1000.0 / f64::from(RICH_MAX_HZ);
        let max_ms = 1000.0 / f64::from(RICH_MIN_HZ);
        prop_assert!(interval >= min_ms - 1e-9);
        prop_assert!(interval <= max_ms + 1e-9);

        let mut wrong_hz = cadence;
        wrong_hz.target_hz = bad_hz;
        prop_assert!(matches!(
            wrong_hz.validate(),
            Err(RichProfileError::InvalidCadence(_))
        ));

        let mut zero_tick = cadence;
        zero_tick.tick_rate_hz = 0;
        prop_assert!(matches!(
            zero_tick.validate(),
            Err(RichProfileError::InvalidCadence(_))
        ));

        let mut high_extrap = cadence;
        high_extrap.max_extrapolation_ms = MAX_EXTRAPOLATION_MS.saturating_add(extra_extrap);
        prop_assert!(matches!(
            high_extrap.validate(),
            Err(RichProfileError::InvalidCadence(_))
        ));

        let mut zero_jitter = cadence;
        zero_jitter.jitter_buffer_frames = 0;
        prop_assert!(matches!(
            zero_jitter.validate(),
            Err(RichProfileError::InvalidCadence(_))
        ));
    }

    #[test]
    fn rich_replica_envelope_digest_and_sequence_invariants(
        room_id in valid_id_strategy(),
        epoch in any::<u64>(),
        base_seq in 0u64..=100_000u64,
        seq_delta in 0u64..=10_000u64,
        is_snapshot in any::<bool>(),
        sync_state in sync_state_strategy(),
        cadence in valid_cadence_strategy(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        flip_idx in 0usize..32usize,
        bad_sync in 3u8..=u8::MAX,
    ) {
        let head_seq = base_seq + seq_delta;
        let env = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload,
        )
        .unwrap();

        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        prop_assert!(env.validate().is_ok());

        let mut bad_digest = env.clone();
        bad_digest.payload_blake3[flip_idx] ^= 0x01;
        prop_assert!(matches!(
            bad_digest.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        let mut bad_sync_env = env.clone();
        bad_sync_env.sync_state = bad_sync;
        prop_assert!(matches!(
            bad_sync_env.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        if base_seq > 0 {
            let mut reversed_seq = env;
            reversed_seq.head_seq = base_seq - 1;
            prop_assert!(matches!(
                reversed_seq.validate(),
                Err(RichProfileError::InvalidReplica(_))
            ));
        }
    }

    #[test]
    fn prefetch_hint_uniqueness_and_bounds(
        rooms in prop::collection::btree_set(valid_id_strategy(), 1..=MAX_PREFETCH_ROOMS),
        cabinets in prop::collection::btree_set(valid_id_strategy(), 0..=8),
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = rooms.into_iter().collect();
        let cabinet_ids: Vec<String> = cabinets.into_iter().collect();

        let hint = PrefetchHint {
            room_ids: room_ids.clone(),
            cabinet_ids: cabinet_ids.clone(),
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        let mut dup_rooms = vec![room_ids[0].clone(), room_ids[0].clone()];
        let dup_hint = PrefetchHint {
            room_ids: dup_rooms.drain(..).collect(),
            cabinet_ids,
            priority,
        };
        prop_assert!(matches!(
            dup_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));
    }

    #[test]
    fn asset_descriptor_https_and_size_bounds(
        asset_id in valid_id_strategy(),
        host in "[a-z][a-z0-9-]{1,12}\\.[a-z]{2,6}",
        path in "[a-z0-9/_-]{1,24}",
        byte_len in 1u64..=MAX_ASSET_BYTES,
        blake3_digest in any::<[u8; 32]>(),
        immutable in any::<bool>(),
    ) {
        let valid = AssetDescriptor {
            asset_id,
            blake3_digest,
            url: format!("https://{host}/{path}"),
            byte_len,
            content_type: String::from("application/octet-stream"),
            immutable,
        };
        prop_assert!(valid.validate().is_ok());

        let mut http_only = valid.clone();
        http_only.url = format!("http://{host}/{path}");
        prop_assert!(matches!(
            http_only.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut with_userinfo = valid.clone();
        with_userinfo.url = format!("https://user@{host}/{path}");
        prop_assert!(matches!(
            with_userinfo.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut zero_len = valid.clone();
        zero_len.byte_len = 0;
        prop_assert!(matches!(
            zero_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut over_len = valid;
        over_len.byte_len = MAX_ASSET_BYTES + 1;
        prop_assert!(matches!(
            over_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));
    }
}
