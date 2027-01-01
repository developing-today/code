//! Property-based tests for `id_sync::rich_profile` (`InterpolationCadence`,
//! `RichReplicaEnvelope`, `PrefetchHint`, `AssetDescriptor`, `RichMessage`,
//! and `encode_rich_frame` / `decode_rich_frame`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::profile_negotiation::{
    CAP_ASSET_DESCRIPTORS, CAP_FULL_REPLICA, CAP_PREFETCH_HINTS, FrameMetadata,
    NegotiatedSession, NegotiationConfig, NegotiationError, ProfileSession, QosTier, SessionRole,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ID_LEN, MAX_PREFETCH_ROOMS,
    PrefetchHint, RICH_MAX_HZ, RICH_MAX_PAYLOAD_BYTES, RICH_MIN_HZ, RichMessage, RichProfileError,
    RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use id_sync::wire_frame::FrameKind;
use proptest::prelude::*;

fn negotiate_session(
    profile: WireProfile,
    capabilities_override: Option<u32>,
) -> Result<NegotiatedSession, NegotiationError> {
    let mut client_cfg = NegotiationConfig::for_profile(profile);
    if let Some(caps) = capabilities_override {
        client_cfg.capabilities = caps;
    }
    let mut client = ProfileSession::new(SessionRole::Initiator, client_cfg, false)?;
    let mut server = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )?;
    let hello = client.start_hello([1u8; 32], None, 1_000, [7u8; 16])?;
    let (_server_session, accept) = server.accept_hello_frame(&hello, [2u8; 32], None, 1_001)?;
    client.handle_response_frame(&accept)
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
        Just(QosTier::BulkBackfill),
    ]
}

fn arb_valid_cadence() -> impl Strategy<Value = InterpolationCadence> {
    (RICH_MIN_HZ..=RICH_MAX_HZ).prop_flat_map(|target_hz| {
        (
            Just(target_hz),
            1u16..=target_hz,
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
    })
}

fn arb_safe_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

fn arb_valid_prefetch() -> impl Strategy<Value = PrefetchHint> {
    (
        prop::collection::btree_set(arb_safe_id(), 0..=4),
        prop::collection::btree_set(arb_safe_id(), 0..=6),
        any::<u8>(),
    )
        .prop_map(|(rooms, cabinets, priority)| PrefetchHint {
            room_ids: rooms.into_iter().collect(),
            cabinet_ids: cabinets.into_iter().collect(),
            priority,
        })
}

fn arb_valid_asset() -> impl Strategy<Value = AssetDescriptor> {
    (
        arb_safe_id(),
        any::<[u8; 32]>(),
        "[a-z0-9]{1,12}",
        "[a-z0-9_-]{1,24}",
        1u64..=MAX_ASSET_BYTES,
        prop_oneof![
            Just("application/octet-stream".to_owned()),
            Just("model/gltf-binary".to_owned()),
            Just("image/webp".to_owned()),
            Just("audio/ogg".to_owned()),
        ],
        any::<bool>(),
    )
        .prop_map(
            |(asset_id, blake3_digest, sub, path, byte_len, content_type, immutable)| {
                AssetDescriptor {
                    asset_id,
                    blake3_digest,
                    url: format!("https://{sub}.cdn.example.com/assets/{path}.bin"),
                    byte_len,
                    content_type,
                    immutable,
                }
            },
        )
}

#[test]
fn decode_rich_frame_rejects_trailing_bytes_and_nonzero_flags()
-> Result<(), Box<dyn std::error::Error>> {
    let session = negotiate_session(WireProfile::Rich, None)?;
    let hint = PrefetchHint {
        room_ids: vec!["room-alpha".to_owned()],
        cabinet_ids: vec!["cab-01".to_owned()],
        priority: 3,
    };
    let msg = RichMessage::Prefetch(hint);
    let mut payload = postcard::to_allocvec(&msg)?;
    payload.push(0xAA);

    let meta = FrameMetadata {
        profile: WireProfile::Rich,
        qos: QosTier::StateReliable,
        sync_state: SyncState::Live,
        interest: None,
    };
    let trailing_bytes = session.encode_frame(
        FrameKind::Direct,
        0,
        [1u8; 32],
        None,
        1,
        1,
        1_000,
        &meta,
        Vec::new(),
        payload,
    )?;
    assert!(matches!(
        decode_rich_frame(&session, &trailing_bytes),
        Err(RichProfileError::Trailing(1))
    ));

    let clean_payload = postcard::to_allocvec(&msg)?;
    let flagged_bytes = session.encode_frame(
        FrameKind::Direct,
        1,
        [1u8; 32],
        None,
        1,
        2,
        1_001,
        &meta,
        Vec::new(),
        clean_payload,
    )?;
    assert!(matches!(
        decode_rich_frame(&session, &flagged_bytes),
        Err(RichProfileError::InvalidReplica(_))
    ));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn interpolation_cadence_valid_bounds_and_interval(cadence in arb_valid_cadence()) {
        prop_assert!(cadence.validate().is_ok());
        let expected_ms = 1_000.0 / f64::from(cadence.target_hz);
        let actual_ms = cadence.frame_interval_ms();
        prop_assert!((actual_ms - expected_ms).abs() < 1e-9);
    }

    #[test]
    fn interpolation_cadence_rejects_invalid_bounds(
        bad_low_hz in 0u16..RICH_MIN_HZ,
        bad_high_hz in (RICH_MAX_HZ + 1)..=1_000u16,
        bad_extrap in (MAX_EXTRAPOLATION_MS + 1)..=5_000u16,
        bad_jitter in (MAX_JITTER_BUFFER_FRAMES + 1)..=u8::MAX,
    ) {
        let low = InterpolationCadence {
            target_hz: bad_low_hz,
            tick_rate_hz: 1,
            max_extrapolation_ms: 0,
            jitter_buffer_frames: 1,
        };
        prop_assert!(matches!(low.validate(), Err(RichProfileError::InvalidCadence(_))));

        let high = InterpolationCadence {
            target_hz: bad_high_hz,
            tick_rate_hz: 30,
            max_extrapolation_ms: 0,
            jitter_buffer_frames: 1,
        };
        prop_assert!(matches!(high.validate(), Err(RichProfileError::InvalidCadence(_))));

        let zero_tick = InterpolationCadence {
            target_hz: RICH_MIN_HZ,
            tick_rate_hz: 0,
            max_extrapolation_ms: 0,
            jitter_buffer_frames: 1,
        };
        prop_assert!(matches!(zero_tick.validate(), Err(RichProfileError::InvalidCadence(_))));

        // Production bounds tick_rate_hz only from below (> 0); a tick
        // faster than the target cadence is not refused. The jitter
        // buffer, by contrast, must hold at least one frame.
        let fast_tick = InterpolationCadence {
            target_hz: RICH_MIN_HZ,
            tick_rate_hz: RICH_MIN_HZ + 1,
            max_extrapolation_ms: 0,
            jitter_buffer_frames: 1,
        };
        prop_assert!(fast_tick.validate().is_ok());

        let zero_jitter = InterpolationCadence {
            target_hz: RICH_MIN_HZ,
            tick_rate_hz: RICH_MIN_HZ,
            max_extrapolation_ms: 0,
            jitter_buffer_frames: 0,
        };
        prop_assert!(matches!(zero_jitter.validate(), Err(RichProfileError::InvalidCadence(_))));

        let extrap = InterpolationCadence {
            target_hz: RICH_MAX_HZ,
            tick_rate_hz: RICH_MIN_HZ,
            max_extrapolation_ms: bad_extrap,
            jitter_buffer_frames: 1,
        };
        prop_assert!(matches!(extrap.validate(), Err(RichProfileError::InvalidCadence(_))));

        let jitter = InterpolationCadence {
            target_hz: RICH_MAX_HZ,
            tick_rate_hz: RICH_MIN_HZ,
            max_extrapolation_ms: 0,
            jitter_buffer_frames: bad_jitter,
        };
        prop_assert!(matches!(jitter.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    #[test]
    fn replica_envelope_validates_and_detects_corruption(
        room_id in arb_safe_id(),
        epoch in any::<u64>(),
        base_seq in 0u64..100_000u64,
        delta in 0u64..10_000u64,
        is_snapshot in any::<bool>(),
        sync_state in arb_sync_state(),
        cadence in arb_valid_cadence(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let head_seq = base_seq + delta;
        let env = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("replica new failed: {err}")))?;

        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        prop_assert_eq!(env.payload_blake3, *blake3::hash(&payload).as_bytes());
        prop_assert!(env.validate().is_ok());

        let mut bad_digest = env.clone();
        bad_digest.payload_blake3[0] ^= 0xFF;
        prop_assert!(matches!(bad_digest.validate(), Err(RichProfileError::InvalidReplica(_))));

        let mut bad_sync = env.clone();
        bad_sync.sync_state = 99;
        prop_assert_eq!(bad_sync.sync_state_enum(), None);
        prop_assert!(matches!(bad_sync.validate(), Err(RichProfileError::InvalidReplica(_))));

        if base_seq > 0 {
            let mut reversed_seq = env;
            reversed_seq.head_seq = base_seq - 1;
            prop_assert!(matches!(reversed_seq.validate(), Err(RichProfileError::InvalidReplica(_))));
        }
    }

    #[test]
    fn replica_envelope_rejects_oversized_payload(cadence in arb_valid_cadence()) {
        let oversized = vec![0u8; RICH_MAX_PAYLOAD_BYTES + 1];
        let res = RichReplicaEnvelope::new(
            "room-1".to_owned(),
            1,
            0,
            1,
            true,
            SyncState::Live,
            cadence,
            1,
            oversized,
        );
        prop_assert!(matches!(res, Err(RichProfileError::InvalidReplica(_))));
    }

    #[test]
    fn prefetch_hint_validates_and_rejects_duplicates_or_overflow(
        hint in arb_valid_prefetch(),
        dup_id in arb_safe_id(),
    ) {
        prop_assert!(hint.validate().is_ok());

        let dup = PrefetchHint {
            room_ids: vec![dup_id.clone(), dup_id],
            cabinet_ids: Vec::new(),
            priority: 1,
        };
        prop_assert!(matches!(dup.validate(), Err(RichProfileError::InvalidPrefetch(_))));

        let too_many_rooms = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("r{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority: 1,
        };
        prop_assert!(matches!(too_many_rooms.validate(), Err(RichProfileError::InvalidPrefetch(_))));

        let too_many_cabs = PrefetchHint {
            room_ids: Vec::new(),
            cabinet_ids: (0..=MAX_PREFETCH_CABINETS).map(|i| format!("c{i}")).collect(),
            priority: 1,
        };
        prop_assert!(matches!(too_many_cabs.validate(), Err(RichProfileError::InvalidPrefetch(_))));

        let too_long = PrefetchHint {
            room_ids: vec!["a".repeat(MAX_PREFETCH_ID_LEN + 1)],
            cabinet_ids: Vec::new(),
            priority: 1,
        };
        prop_assert!(matches!(too_long.validate(), Err(RichProfileError::InvalidPrefetch(_))));
    }

    #[test]
    fn asset_descriptor_validates_and_rejects_unsafe_urls_and_bounds(
        asset in arb_valid_asset(),
    ) {
        prop_assert!(asset.validate().is_ok());

        let mut http_asset = asset.clone();
        http_asset.url = "http://cdn.example.com/a.bin".to_owned();
        prop_assert!(matches!(http_asset.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut userinfo = asset.clone();
        userinfo.url = "https://user@cdn.example.com/a.bin".to_owned();
        prop_assert!(matches!(userinfo.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut crlf = asset.clone();
        crlf.url = "https://cdn.example.com/a%250d%0a.bin".to_owned();
        prop_assert!(matches!(crlf.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut zero_len = asset.clone();
        zero_len.byte_len = 0;
        prop_assert!(matches!(zero_len.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut huge_len = asset.clone();
        huge_len.byte_len = MAX_ASSET_BYTES + 1;
        prop_assert!(matches!(huge_len.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut bad_mime = asset;
        bad_mime.content_type = "not-a-mime".to_owned();
        prop_assert!(matches!(bad_mime.validate(), Err(RichProfileError::InvalidAsset(_))));
    }

    #[test]
    fn rich_frame_roundtrips_on_rich_and_server_sessions(
        use_server in any::<bool>(),
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        hint in arb_valid_prefetch(),
        asset in arb_valid_asset(),
        cadence in arb_valid_cadence(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let profile = if use_server {
            WireProfile::Server
        } else {
            WireProfile::Rich
        };
        let session = negotiate_session(profile, None)
            .map_err(|err| TestCaseError::fail(format!("negotiate failed: {err}")))?;

        let replica = RichReplicaEnvelope::new(
            "room-main".to_owned(),
            1,
            10,
            15,
            false,
            sync_state,
            cadence,
            4,
            payload,
        )
        .map_err(|err| TestCaseError::fail(format!("replica failed: {err}")))?;

        for msg in [
            RichMessage::Replica(replica),
            RichMessage::Prefetch(hint),
            RichMessage::Asset(asset),
        ] {
            let wire = encode_rich_frame(
                &session,
                sender,
                None,
                stream_id,
                sequence,
                timestamp_ms,
                qos,
                sync_state,
                None,
                &msg,
            )
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;

            let (frame, meta, decoded) = decode_rich_frame(&session, &wire)
                .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;

            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(meta.profile, profile);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(decoded, msg);
        }
    }

    #[test]
    fn rich_frame_enforces_profile_floor_and_capabilities(
        hint in arb_valid_prefetch(),
        asset in arb_valid_asset(),
        cadence in arb_valid_cadence(),
    ) {
        for low_profile in [WireProfile::Thin, WireProfile::Standard] {
            let low_session = negotiate_session(low_profile, None)
                .map_err(|err| TestCaseError::fail(format!("negotiate failed: {err}")))?;
            let err = encode_rich_frame(
                &low_session,
                [1u8; 32],
                None,
                1,
                1,
                1_000,
                QosTier::StateReliable,
                SyncState::Live,
                None,
                &RichMessage::Prefetch(hint.clone()),
            );
            prop_assert!(matches!(err, Err(RichProfileError::ProfileDisallowed(p)) if p == low_profile));
        }

        let replica = RichReplicaEnvelope::new(
            "room-cap".to_owned(),
            1,
            0,
            1,
            true,
            SyncState::Live,
            cadence,
            1,
            vec![1, 2, 3],
        )
        .map_err(|err| TestCaseError::fail(format!("replica failed: {err}")))?;

        let all_rich = WireProfile::Rich.capabilities_mask();
        let cases: [(u32, RichMessage); 3] = [
            (CAP_FULL_REPLICA, RichMessage::Replica(replica)),
            (CAP_PREFETCH_HINTS, RichMessage::Prefetch(hint)),
            (CAP_ASSET_DESCRIPTORS, RichMessage::Asset(asset)),
        ];
        for (missing_cap, msg) in cases {
            let reduced = negotiate_session(WireProfile::Rich, Some(all_rich & !missing_cap))
                .map_err(|err| TestCaseError::fail(format!("negotiate failed: {err}")))?;
            let res = encode_rich_frame(
                &reduced,
                [1u8; 32],
                None,
                1,
                1,
                1_000,
                QosTier::StateReliable,
                SyncState::Live,
                None,
                &msg,
            );
            let feature_disallowed = matches!(
                res,
                Err(RichProfileError::Negotiation(
                    NegotiationError::FeatureDisallowed { .. }
                ))
            );
            prop_assert!(feature_disallowed);
        }
    }
}
