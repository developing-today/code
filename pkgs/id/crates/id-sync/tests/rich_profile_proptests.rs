//! Property-based tests for `id_sync::rich_profile` covering interpolation
//! cadence bounds, `RichReplicaEnvelope` digest/sequence validation,
//! `PrefetchHint` uniqueness and size caps, and `AssetDescriptor` HTTPS/MIME
//! strictness (Refs #4406, Refs #20785).

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ,
    RICH_MAX_PAYLOAD_BYTES, RICH_MIN_HZ, RichProfileError, RichReplicaEnvelope,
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

fn any_valid_sync_state() -> Option<SyncState> {
    (0_u8..=u8::MAX).find_map(SyncState::from_wire)
}

proptest! {
    #[test]
    fn interpolation_cadence_validation_matches_contract_bounds(
        target_hz in 0_u16..120_u16,
        tick_rate_hz in 0_u16..240_u16,
        max_extrapolation_ms in 0_u16..1_000_u16,
        jitter_buffer_frames in 0_u8..32_u8,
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
            && (1..=MAX_JITTER_BUFFER_FRAMES).contains(&jitter_buffer_frames);

        let res = cadence.validate();
        prop_assert_eq!(res.is_ok(), expected_ok);
        if expected_ok {
            let interval = cadence.frame_interval_ms();
            prop_assert!(interval.is_finite());
            prop_assert!(interval >= 1000.0 / f64::from(RICH_MAX_HZ) - 1e-9);
            prop_assert!(interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-9);
        } else {
            prop_assert!(matches!(res, Err(RichProfileError::InvalidCadence(_))));
        }
    }

    #[test]
    fn rich_replica_envelope_roundtrip_and_tamper_rejection(
        room_id in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        base_seq in 0_u64..10_000_u64,
        delta in 0_u64..10_000_u64,
        is_snapshot in any::<bool>(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in 0_usize..32_usize,
    ) {
        let Some(sync_state) = any_valid_sync_state() else {
            prop_assert!(false, "expected at least one valid SyncState wire value");
            unreachable!()
        };
        let head_seq = base_seq.saturating_add(delta);
        let env = match RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            valid_cadence(),
            entity_count,
            payload,
        ) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "RichReplicaEnvelope::new failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        prop_assert!(env.validate().is_ok());

        // Flipping any digest bit must fail validation.
        let mut tampered = env.clone();
        tampered.payload_blake3[flip_idx] ^= 0x01;
        prop_assert!(matches!(
            tampered.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        // Inverting head_seq < base_seq must fail validation.
        if head_seq > 0 {
            let mut inverted = env;
            inverted.base_seq = head_seq;
            inverted.head_seq = head_seq - 1;
            prop_assert!(matches!(
                inverted.validate(),
                Err(RichProfileError::InvalidReplica(_))
            ));
        }
    }

    #[test]
    fn rich_replica_rejects_oversize_payload(extra in 1_usize..64_usize) {
        let Some(sync_state) = any_valid_sync_state() else {
            prop_assert!(false, "expected at least one valid SyncState wire value");
            unreachable!()
        };
        let payload = vec![0_u8; RICH_MAX_PAYLOAD_BYTES + extra];
        let res = RichReplicaEnvelope::new(
            String::from("room-oversize"),
            1,
            0,
            1,
            true,
            sync_state,
            valid_cadence(),
            1,
            payload,
        );
        prop_assert!(matches!(res, Err(RichProfileError::InvalidReplica(_))));
    }

    #[test]
    fn prefetch_hint_accepts_unique_bounded_ids_and_rejects_duplicates(
        room_count in 0_usize..=MAX_PREFETCH_ROOMS,
        cab_count in 0_usize..=MAX_PREFETCH_CABINETS,
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = (0..room_count).map(|i| format!("room-{i}")).collect();
        let cabinet_ids: Vec<String> = (0..cab_count).map(|i| format!("cab-{i}")).collect();
        let hint = PrefetchHint {
            room_ids: room_ids.clone(),
            cabinet_ids: cabinet_ids.clone(),
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        if let Some(first) = room_ids.first().cloned()
            && room_ids.len() < MAX_PREFETCH_ROOMS
        {
            let mut dup_rooms = room_ids;
            dup_rooms.push(first);
            let bad = PrefetchHint {
                room_ids: dup_rooms,
                cabinet_ids,
                priority,
            };
            prop_assert!(matches!(
                bad.validate(),
                Err(RichProfileError::InvalidPrefetch(_))
            ));
        }
    }

    #[test]
    fn prefetch_hint_rejects_over_capacity_or_whitespace_ids(
        extra in 1_usize..5_usize,
        priority in any::<u8>(),
    ) {
        let too_many_rooms: Vec<String> = (0..(MAX_PREFETCH_ROOMS + extra))
            .map(|i| format!("r-{i}"))
            .collect();
        let bad_rooms = PrefetchHint {
            room_ids: too_many_rooms,
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            bad_rooms.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        let bad_ws = PrefetchHint {
            room_ids: vec![String::from("room with space")],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            bad_ws.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));
    }

    #[test]
    fn asset_descriptor_accepts_valid_https_and_rejects_non_https_or_bounds(
        asset_id in "[a-z0-9_-]{1,24}",
        host_label in "[a-z0-9]{1,12}",
        path_seg in "[a-z0-9._-]{1,24}",
        byte_len in 1_u64..=MAX_ASSET_BYTES,
        digest in any::<[u8; 32]>(),
        immutable in any::<bool>(),
    ) {
        let valid = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://{host_label}.example.com/{path_seg}"),
            byte_len,
            content_type: String::from("application/octet-stream"),
            immutable,
        };
        prop_assert!(valid.validate().is_ok());

        // Plain http:// must fail closed.
        let mut http_only = valid.clone();
        http_only.url = format!("http://{host_label}.example.com/{path_seg}");
        prop_assert!(matches!(
            http_only.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Userinfo in authority must fail closed.
        let mut userinfo = valid.clone();
        userinfo.url = format!("https://user@{host_label}.example.com/{path_seg}");
        prop_assert!(matches!(
            userinfo.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Zero byte_len or > MAX_ASSET_BYTES must fail closed.
        let mut zero_len = valid.clone();
        zero_len.byte_len = 0;
        prop_assert!(matches!(
            zero_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut over_len = valid;
        over_len.byte_len = MAX_ASSET_BYTES.saturating_add(1);
        prop_assert!(matches!(
            over_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));
    }
}
