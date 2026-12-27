//! Property-based tests for `id_sync::rich_profile` invariants, bounds, and wire codec round-trips.
//!
//! Covers `InterpolationCadence`, `RichReplicaEnvelope`, `PrefetchHint`,
//! `AssetDescriptor`, `RichMessage`, and negotiated `encode_rich_frame` /
//! `decode_rich_frame` enforcement (`Refs #4406`, `Refs #25105`).

use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint,
    RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use proptest::prelude::*;

fn negotiate_session(profile: WireProfile) -> Result<NegotiatedSession, TestCaseError> {
    let mut client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .map_err(|err| TestCaseError::fail(format!("client init failed: {err}")))?;
    let mut server = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .map_err(|err| TestCaseError::fail(format!("server init failed: {err}")))?;

    let hello = client
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, [7u8; 16])
        .map_err(|err| TestCaseError::fail(format!("start_hello failed: {err}")))?;
    let (session, _accept) = server
        .accept_hello_frame(&hello, [2u8; 32], Some([1u8; 32]), 1_001)
        .map_err(|err| TestCaseError::fail(format!("accept_hello_frame failed: {err}")))?;
    Ok(session)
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

fn sync_state_strategy() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn qos_tier_strategy() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
        Just(QosTier::BulkBackfill),
    ]
}

proptest! {
    #[test]
    fn proptest_interpolation_cadence_valid_bounds_and_interval(
        cadence in valid_cadence_strategy()
    ) {
        prop_assert!(cadence.validate().is_ok());
        let interval = cadence.frame_interval_ms();
        prop_assert!(interval.is_finite());
        prop_assert!(interval >= (1000.0 / f64::from(RICH_MAX_HZ)) - 1e-9);
        prop_assert!(interval <= (1000.0 / f64::from(RICH_MIN_HZ)) + 1e-9);
    }

    #[test]
    fn proptest_interpolation_cadence_rejects_out_of_bounds(
        low_hz in 0u16..RICH_MIN_HZ,
        high_hz in (RICH_MAX_HZ + 1)..=u16::MAX,
        bad_extrap in (MAX_EXTRAPOLATION_MS + 1)..=u16::MAX,
        bad_jitter in (MAX_JITTER_BUFFER_FRAMES + 1)..=u8::MAX,
    ) {
        let base = InterpolationCadence {
            target_hz: RICH_MIN_HZ,
            tick_rate_hz: 60,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };

        let mut c_low = base;
        c_low.target_hz = low_hz;
        prop_assert!(matches!(c_low.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_high = base;
        c_high.target_hz = high_hz;
        prop_assert!(matches!(c_high.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_zero_tick = base;
        c_zero_tick.tick_rate_hz = 0;
        prop_assert!(matches!(c_zero_tick.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_extrap = base;
        c_extrap.max_extrapolation_ms = bad_extrap;
        prop_assert!(matches!(c_extrap.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_zero_jitter = base;
        c_zero_jitter.jitter_buffer_frames = 0;
        prop_assert!(matches!(c_zero_jitter.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_high_jitter = base;
        c_high_jitter.jitter_buffer_frames = bad_jitter;
        prop_assert!(matches!(c_high_jitter.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    #[test]
    fn proptest_replica_envelope_roundtrip_and_tamper_detection(
        room_suffix in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        base_seq in 0u64..1_000_000u64,
        delta_seq in 0u64..100_000u64,
        is_snapshot in any::<bool>(),
        sync_state in sync_state_strategy(),
        qos in qos_tier_strategy(),
        cadence in valid_cadence_strategy(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        flip_idx in 0usize..32usize,
    ) {
        let head_seq = base_seq.saturating_add(delta_seq);
        let room_id = format!("room-{room_suffix}");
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
        .map_err(|err| TestCaseError::fail(format!("envelope build failed: {err}")))?;

        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        prop_assert!(env.validate().is_ok());

        let session = negotiate_session(WireProfile::Rich)?;
        let msg = RichMessage::Replica(env.clone());
        let encoded = encode_rich_frame(
            &session,
            [1u8; 32],
            Some([2u8; 32]),
            1,
            head_seq,
            10_000,
            qos,
            sync_state,
            None,
            &msg,
        )
        .map_err(|err| TestCaseError::fail(format!("encode_rich_frame failed: {err}")))?;

        let (_frame, meta, decoded) = decode_rich_frame(&session, &encoded)
            .map_err(|err| TestCaseError::fail(format!("decode_rich_frame failed: {err}")))?;
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, msg);

        let mut tampered_digest = env.clone();
        if let Some(byte) = tampered_digest.payload_blake3.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert!(matches!(
            tampered_digest.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        if base_seq > 0 {
            let mut regressed = env.clone();
            regressed.head_seq = base_seq - 1;
            prop_assert!(matches!(
                regressed.validate(),
                Err(RichProfileError::InvalidReplica(_))
            ));
        }

        let mut bad_sync = env;
        bad_sync.sync_state = 255;
        prop_assert_eq!(bad_sync.sync_state_enum(), None);
        prop_assert!(matches!(
            bad_sync.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));
    }

    #[test]
    fn proptest_prefetch_hint_bounds_and_uniqueness(
        room_count in 0usize..=MAX_PREFETCH_ROOMS,
        cabinet_count in 0usize..=MAX_PREFETCH_CABINETS,
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = (0..room_count).map(|i| format!("r{i}")).collect();
        let cabinet_ids: Vec<String> = (0..cabinet_count).map(|i| format!("c{i}")).collect();
        let hint = PrefetchHint {
            room_ids,
            cabinet_ids,
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        let session = negotiate_session(WireProfile::Rich)?;
        let msg = RichMessage::Prefetch(hint.clone());
        let encoded = encode_rich_frame(
            &session,
            [3u8; 32],
            None,
            2,
            1,
            20_000,
            QosTier::PresenceBestEffort,
            SyncState::Live,
            None,
            &msg,
        )
        .map_err(|err| TestCaseError::fail(format!("encode prefetch failed: {err}")))?;
        let (_frame, _meta, decoded) = decode_rich_frame(&session, &encoded)
            .map_err(|err| TestCaseError::fail(format!("decode prefetch failed: {err}")))?;
        prop_assert_eq!(decoded, msg);

        let dup_hint = PrefetchHint {
            room_ids: vec!["dup-room".to_owned(), "dup-room".to_owned()],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            dup_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        let over_rooms = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("room-{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            over_rooms.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));
    }

    #[test]
    fn proptest_asset_descriptor_validation_and_roundtrip(
        asset_suffix in "[a-z0-9_-]{1,20}",
        host_label in "[a-z0-9]{1,12}",
        path_seg in "[a-z0-9._-]{1,24}",
        byte_len in 1u64..=MAX_ASSET_BYTES,
        digest in any::<[u8; 32]>(),
        immutable in any::<bool>(),
    ) {
        let asset = AssetDescriptor {
            asset_id: format!("asset-{asset_suffix}"),
            blake3_digest: digest,
            url: format!("https://{host_label}.example.com/{path_seg}"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        };
        prop_assert!(asset.validate().is_ok());

        let session = negotiate_session(WireProfile::Rich)?;
        let msg = RichMessage::Asset(asset.clone());
        let encoded = encode_rich_frame(
            &session,
            [4u8; 32],
            None,
            3,
            7,
            30_000,
            QosTier::BulkBackfill,
            SyncState::Live,
            None,
            &msg,
        )
        .map_err(|err| TestCaseError::fail(format!("encode asset failed: {err}")))?;
        let (_frame, _meta, decoded) = decode_rich_frame(&session, &encoded)
            .map_err(|err| TestCaseError::fail(format!("decode asset failed: {err}")))?;
        prop_assert_eq!(decoded, msg);

        let mut http_asset = asset.clone();
        http_asset.url = format!("http://{host_label}.example.com/{path_seg}");
        prop_assert!(matches!(
            http_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut userinfo_asset = asset.clone();
        userinfo_asset.url = format!("https://user@{host_label}.example.com/{path_seg}");
        prop_assert!(matches!(
            userinfo_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut crlf_asset = asset.clone();
        crlf_asset.url = format!("https://{host_label}.example.com/{path_seg}%250d");
        prop_assert!(matches!(
            crlf_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut zero_len_asset = asset.clone();
        zero_len_asset.byte_len = 0;
        prop_assert!(matches!(
            zero_len_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut over_len_asset = asset.clone();
        over_len_asset.byte_len = MAX_ASSET_BYTES + 1;
        prop_assert!(matches!(
            over_len_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut bad_mime_asset = asset;
        bad_mime_asset.content_type = "text/plain; charset=utf-8".to_owned();
        prop_assert!(matches!(
            bad_mime_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));
    }

    #[test]
    fn proptest_lower_profiles_rejected_by_rich_codec(
        profile in prop_oneof![Just(WireProfile::Thin), Just(WireProfile::Standard)],
        priority in any::<u8>(),
    ) {
        let session = negotiate_session(profile)?;
        let msg = RichMessage::Prefetch(PrefetchHint {
            room_ids: vec!["r0".to_owned()],
            cabinet_ids: Vec::new(),
            priority,
        });
        let err = encode_rich_frame(
            &session,
            [5u8; 32],
            None,
            1,
            1,
            1_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        );
        prop_assert_eq!(err, Err(RichProfileError::ProfileDisallowed(profile)));
        let dec_err = decode_rich_frame(&session, &[]);
        prop_assert_eq!(dec_err, Err(RichProfileError::ProfileDisallowed(profile)));
    }
}
