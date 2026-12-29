//! Property-based tests for `id_sync::rich_profile`.
//!
//! Covers `InterpolationCadence` boundaries and frame intervals,
//! `RichReplicaEnvelope` BLAKE3 integrity and sequence ordering,
//! `PrefetchHint` uniqueness and count bounds, `AssetDescriptor` HTTPS and
//! byte-length bounds, and negotiated `encode_rich_frame` / `decode_rich_frame`
//! round-trips and profile gating.
//!
//! Refs #4406, #27689.

use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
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
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, [9u8; 16])
        .map_err(|err| TestCaseError::fail(format!("start_hello failed: {err}")))?;
    let (session, _accept) = server
        .accept_hello_frame(&hello, [2u8; 32], Some([1u8; 32]), 1_001)
        .map_err(|err| TestCaseError::fail(format!("accept_hello_frame failed: {err}")))?;
    Ok(session)
}

fn valid_cadence() -> impl Strategy<Value = InterpolationCadence> {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Valid `InterpolationCadence` values pass `validate()` with frame intervals
    /// inside `[1000/60, 1000/30]` ms; violating any bound yields `InvalidCadence`.
    #[test]
    fn prop_interpolation_cadence_boundaries_and_frame_interval(
        cadence in valid_cadence(),
        low_hz in 0u16..RICH_MIN_HZ,
        high_hz in (RICH_MAX_HZ + 1)..=500u16,
        over_extrap in (MAX_EXTRAPOLATION_MS + 1)..=2_000u16,
        over_jitter in (MAX_JITTER_BUFFER_FRAMES + 1)..=64u8,
    ) {
        prop_assert!(cadence.validate().is_ok());
        let interval = cadence.frame_interval_ms();
        prop_assert!(interval >= (1000.0 / f64::from(RICH_MAX_HZ)) - 1e-6);
        prop_assert!(interval <= (1000.0 / f64::from(RICH_MIN_HZ)) + 1e-6);

        let mut bad_low = cadence;
        bad_low.target_hz = low_hz;
        prop_assert!(matches!(bad_low.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut bad_high = cadence;
        bad_high.target_hz = high_hz;
        prop_assert!(matches!(bad_high.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut bad_tick = cadence;
        bad_tick.tick_rate_hz = 0;
        prop_assert!(matches!(bad_tick.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut bad_extrap = cadence;
        bad_extrap.max_extrapolation_ms = over_extrap;
        prop_assert!(matches!(bad_extrap.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut bad_jitter = cadence;
        bad_jitter.jitter_buffer_frames = over_jitter;
        prop_assert!(matches!(bad_jitter.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    /// `RichReplicaEnvelope::new` binds `payload_blake3`, round-trips through
    /// `encode_rich_frame` / `decode_rich_frame`, and rejects digest tampering or
    /// `head_seq < base_seq`.
    #[test]
    fn prop_replica_envelope_roundtrip_and_digest_tamper_detection(
        room_suffix in "[a-z0-9_-]{1,20}",
        epoch in any::<u64>(),
        base_seq in 0u64..=10_000,
        delta_seq in 0u64..=1_000,
        is_snapshot in any::<bool>(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        cadence in valid_cadence(),
        flip_idx in 0usize..32,
    ) {
        let room_id = format!("room-{room_suffix}");
        let head_seq = base_seq + delta_seq;
        let Ok(env) = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            SyncState::Live,
            cadence,
            entity_count,
            payload.clone(),
        ) else {
            prop_assert!(false, "RichReplicaEnvelope::new failed on valid inputs");
            return Ok(());
        };
        prop_assert_eq!(env.sync_state_enum(), Some(SyncState::Live));
        prop_assert_eq!(env.payload_blake3, *blake3::hash(&payload).as_bytes());

        let session = negotiate_session(WireProfile::Rich)?;
        let msg = RichMessage::Replica(env.clone());
        let Ok(wire) = encode_rich_frame(
            &session,
            [3u8; 32],
            Some([4u8; 32]),
            1,
            1,
            1_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        ) else {
            prop_assert!(false, "encode_rich_frame failed");
            return Ok(());
        };

        let Ok((_frame, _meta, decoded)) = decode_rich_frame(&session, &wire) else {
            prop_assert!(false, "decode_rich_frame failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, msg);

        // Digest tamper is rejected.
        let mut tampered = env;
        tampered.payload_blake3[flip_idx] ^= 0x01;
        prop_assert!(matches!(tampered.validate(), Err(RichProfileError::InvalidReplica(_))));

        // head_seq < base_seq is rejected.
        if base_seq > 0 {
            let bad_seq = RichReplicaEnvelope::new(
                room_id,
                epoch,
                base_seq,
                base_seq - 1,
                false,
                SyncState::Live,
                cadence,
                entity_count,
                payload,
            );
            prop_assert!(matches!(bad_seq, Err(RichProfileError::InvalidReplica(_))));
        }
    }

    /// `PrefetchHint` validates and round-trips unique bounded room/cabinet IDs,
    /// while rejecting duplicate IDs and room counts above `MAX_PREFETCH_ROOMS`.
    #[test]
    fn prop_prefetch_hint_uniqueness_and_count_bounds(
        room_count in 0usize..=MAX_PREFETCH_ROOMS,
        cab_count in 0usize..=8,
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = (0..room_count).map(|i| format!("rm-{i}")).collect();
        let cabinet_ids: Vec<String> = (0..cab_count).map(|i| format!("cab-{i}")).collect();
        let hint = PrefetchHint {
            room_ids,
            cabinet_ids,
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        let session = negotiate_session(WireProfile::Rich)?;
        let msg = RichMessage::Prefetch(hint);
        let Ok(wire) = encode_rich_frame(
            &session,
            [5u8; 32],
            None,
            2,
            1,
            2_000,
            QosTier::PresenceBestEffort,
            SyncState::Live,
            None,
            &msg,
        ) else {
            prop_assert!(false, "encode_rich_frame for Prefetch failed");
            return Ok(());
        };
        let Ok((_frame, _meta, decoded)) = decode_rich_frame(&session, &wire) else {
            prop_assert!(false, "decode_rich_frame for Prefetch failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, msg);

        // Duplicate room_id rejected.
        let dup_hint = PrefetchHint {
            room_ids: vec!["rm-dup".to_owned(), "rm-dup".to_owned()],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(dup_hint.validate(), Err(RichProfileError::InvalidPrefetch(_))));

        // Exceeding MAX_PREFETCH_ROOMS rejected.
        let over_hint = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("r-{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(over_hint.validate(), Err(RichProfileError::InvalidPrefetch(_))));
    }

    /// `AssetDescriptor` accepts valid `https://` URLs with bounded sizes and
    /// rejects `http://`, zero byte length, or sizes above `MAX_ASSET_BYTES`.
    #[test]
    fn prop_asset_descriptor_https_and_size_bounds(
        asset_suffix in "[a-z0-9_-]{1,20}",
        digest in any::<[u8; 32]>(),
        byte_len in 1u64..=MAX_ASSET_BYTES,
        immutable in any::<bool>(),
    ) {
        let asset = AssetDescriptor {
            asset_id: format!("asset-{asset_suffix}"),
            blake3_digest: digest,
            url: format!("https://cdn.example.com/assets/{asset_suffix}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        };
        prop_assert!(asset.validate().is_ok());

        let session = negotiate_session(WireProfile::Rich)?;
        let msg = RichMessage::Asset(asset.clone());
        let Ok(wire) = encode_rich_frame(
            &session,
            [6u8; 32],
            None,
            3,
            1,
            3_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        ) else {
            prop_assert!(false, "encode_rich_frame for Asset failed");
            return Ok(());
        };
        let Ok((_frame, _meta, decoded)) = decode_rich_frame(&session, &wire) else {
            prop_assert!(false, "decode_rich_frame for Asset failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, msg);

        let mut http_asset = asset.clone();
        http_asset.url = format!("http://cdn.example.com/assets/{asset_suffix}.bin");
        prop_assert!(matches!(http_asset.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut zero_asset = asset.clone();
        zero_asset.byte_len = 0;
        prop_assert!(matches!(zero_asset.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut over_asset = asset;
        over_asset.byte_len = MAX_ASSET_BYTES.saturating_add(1);
        prop_assert!(matches!(over_asset.validate(), Err(RichProfileError::InvalidAsset(_))));
    }

    /// Negotiated `Thin` and `Standard` sessions refuse `encode_rich_frame`
    /// with `RichProfileError::ProfileDisallowed`.
    #[test]
    fn prop_thin_and_standard_profiles_reject_rich_frames(
        profile in prop_oneof![Just(WireProfile::Thin), Just(WireProfile::Standard)],
    ) {
        let session = negotiate_session(profile)?;
        let msg = RichMessage::Prefetch(PrefetchHint {
            room_ids: vec!["rm-1".to_owned()],
            cabinet_ids: Vec::new(),
            priority: 1,
        });
        let res = encode_rich_frame(
            &session,
            [7u8; 32],
            None,
            4,
            1,
            4_000,
            QosTier::PresenceBestEffort,
            SyncState::Live,
            None,
            &msg,
        );
        prop_assert_eq!(res, Err(RichProfileError::ProfileDisallowed(profile)));
    }
}
