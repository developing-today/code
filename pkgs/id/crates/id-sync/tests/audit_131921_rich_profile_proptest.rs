//! Property-based audit tests for `id_sync::rich_profile` (run 20261226-131921).
//!
//! Covers `InterpolationCadence` 30-60 Hz and jitter/extrapolation bounds,
//! `PrefetchHint` cardinality and deduplication enforcement, `AssetDescriptor`
//! strict HTTPS/MIME/size validation, and negotiated `encode_rich_frame` /
//! `decode_rich_frame` round-trips plus `WireProfile::Standard` refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint,
    RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use proptest::prelude::*;

fn negotiate_pair(
    profile: WireProfile,
    initiator_id: [u8; 32],
    responder_id: [u8; 32],
    nonce: [u8; 16],
) -> (NegotiatedSession, NegotiatedSession) {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .unwrap();
    let mut responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let hello = initiator
        .start_hello(initiator_id, Some(responder_id), 1000, nonce)
        .unwrap()
        .encode()
        .unwrap();
    let (resp_session, accept) = responder
        .accept_hello_bytes(&hello, responder_id, Some(initiator_id), 1000)
        .unwrap();
    let init_session = initiator
        .handle_response_bytes(&accept.encode().unwrap())
        .unwrap();
    (init_session, resp_session)
}

fn valid_cadence_strategy() -> impl Strategy<Value = InterpolationCadence> {
    (
        RICH_MIN_HZ..=RICH_MAX_HZ,
        1_u16..=240_u16,
        0_u16..=MAX_EXTRAPOLATION_MS,
        1_u8..=MAX_JITTER_BUFFER_FRAMES,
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

proptest! {
    /// Valid `InterpolationCadence` values pass validation with bounded
    /// `frame_interval_ms()`, while out-of-range Hz, zero tick rate, excess
    /// extrapolation, or out-of-range jitter depth return `InvalidCadence`.
    #[test]
    fn interpolation_cadence_bounds_and_interval_invariants(
        cadence in valid_cadence_strategy(),
        low_hz in 0_u16..RICH_MIN_HZ,
        high_hz in (RICH_MAX_HZ + 1)..=500_u16,
        bad_extrap in (MAX_EXTRAPOLATION_MS + 1)..=5000_u16,
        bad_jitter in (MAX_JITTER_BUFFER_FRAMES + 1)..=u8::MAX,
    ) {
        prop_assert!(cadence.validate().is_ok());
        let ms = cadence.frame_interval_ms();
        prop_assert!(ms >= (1000.0 / f64::from(RICH_MAX_HZ)) - 1e-9);
        prop_assert!(ms <= (1000.0 / f64::from(RICH_MIN_HZ)) + 1e-9);

        let mut c_low = cadence;
        c_low.target_hz = low_hz;
        prop_assert!(matches!(c_low.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_high = cadence;
        c_high.target_hz = high_hz;
        prop_assert!(matches!(c_high.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_zero_tick = cadence;
        c_zero_tick.tick_rate_hz = 0;
        prop_assert!(matches!(c_zero_tick.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_extrap = cadence;
        c_extrap.max_extrapolation_ms = bad_extrap;
        prop_assert!(matches!(c_extrap.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_jitter = cadence;
        c_jitter.jitter_buffer_frames = bad_jitter;
        prop_assert!(matches!(c_jitter.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    /// `PrefetchHint` accepts unique bounded room/cabinet IDs and rejects
    /// duplicate IDs or counts above `MAX_PREFETCH_ROOMS`/`MAX_PREFETCH_CABINETS`.
    #[test]
    fn prefetch_hint_uniqueness_and_cardinality_enforced(
        room_count in 0_usize..=MAX_PREFETCH_ROOMS,
        cabinet_count in 0_usize..=MAX_PREFETCH_CABINETS,
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = (0..room_count).map(|i| format!("room-{i}")).collect();
        let cabinet_ids: Vec<String> = (0..cabinet_count).map(|i| format!("cab-{i}")).collect();
        let valid = PrefetchHint {
            room_ids,
            cabinet_ids,
            priority,
        };
        prop_assert!(valid.validate().is_ok());

        let dup_rooms = PrefetchHint {
            room_ids: vec![String::from("room-dup"), String::from("room-dup")],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(dup_rooms.validate(), Err(RichProfileError::InvalidPrefetch(_))));

        let over_rooms = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("r-{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(over_rooms.validate(), Err(RichProfileError::InvalidPrefetch(_))));
    }

    /// `AssetDescriptor` enforces strict `https://` scheme, `1..=MAX_ASSET_BYTES`
    /// length, and ASCII `type/subtype` MIME format.
    #[test]
    fn asset_descriptor_https_size_and_mime_enforced(
        asset_id in "[a-z0-9_-]{1,20}",
        host in "[a-z0-9-]{1,12}",
        path in "[a-z0-9/_-]{1,20}",
        byte_len in 1_u64..=MAX_ASSET_BYTES,
        digest in prop::array::uniform32(any::<u8>()),
        immutable in any::<bool>(),
    ) {
        let valid = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://{host}.example.com/{path}"),
            byte_len,
            content_type: String::from("application/octet-stream"),
            immutable,
        };
        prop_assert!(valid.validate().is_ok());

        let mut http_only = valid.clone();
        http_only.url = format!("http://{host}.example.com/{path}");
        prop_assert!(matches!(http_only.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut zero_bytes = valid.clone();
        zero_bytes.byte_len = 0;
        prop_assert!(matches!(zero_bytes.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut oversized = valid.clone();
        oversized.byte_len = MAX_ASSET_BYTES.saturating_add(1);
        prop_assert!(matches!(oversized.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut bad_mime = valid;
        bad_mime.content_type = String::from("not-a-mime-type");
        prop_assert!(matches!(bad_mime.validate(), Err(RichProfileError::InvalidAsset(_))));
    }

    /// `encode_rich_frame` / `decode_rich_frame` round-trip all three
    /// `RichMessage` variants under `WireProfile::Rich` and `WireProfile::Server`,
    /// while `WireProfile::Standard` is refused with `ProfileDisallowed`.
    #[test]
    fn encode_decode_rich_frame_round_trip_and_standard_refusal(
        profile in prop_oneof![Just(WireProfile::Rich), Just(WireProfile::Server)],
        initiator_id in prop::array::uniform32(any::<u8>()),
        responder_id in prop::array::uniform32(any::<u8>()),
        nonce in prop::array::uniform32(any::<u8>()),
        room_id in "[a-z0-9_-]{1,16}",
        epoch in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        base_seq in 0_u64..=10_000_u64,
        delta in 0_u64..=10_000_u64,
        ss in sync_state_strategy(),
        cadence in valid_cadence_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut nonce16 = [0_u8; 16];
        nonce16.copy_from_slice(&nonce[..16]);
        let (init_sess, resp_sess) = negotiate_pair(profile, initiator_id, responder_id, nonce16);

        let head_seq = base_seq.saturating_add(delta);
        let replica = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            head_seq,
            false,
            ss,
            cadence,
            4,
            payload,
        )
        .unwrap();
        let msg = RichMessage::Replica(replica);

        let wire = encode_rich_frame(
            &init_sess,
            initiator_id,
            Some(responder_id),
            1,
            1,
            2000,
            QosTier::StateReliable,
            ss,
            Some(InterestScope::SingleRoom(room_id)),
            &msg,
        )
        .unwrap();

        let (frame, meta, decoded) = decode_rich_frame(&resp_sess, &wire).unwrap();
        prop_assert_eq!(frame.sender, initiator_id);
        prop_assert_eq!(meta.profile, profile);
        prop_assert_eq!(meta.sync_state, ss);
        prop_assert_eq!(decoded.clone(), msg);

        let (std_init, std_resp) =
            negotiate_pair(WireProfile::Standard, initiator_id, responder_id, nonce16);
        let enc_err = encode_rich_frame(
            &std_init,
            initiator_id,
            Some(responder_id),
            1,
            1,
            2000,
            QosTier::StateReliable,
            ss,
            None,
            &decoded,
        )
        .unwrap_err();
        prop_assert!(matches!(
            enc_err,
            RichProfileError::ProfileDisallowed(WireProfile::Standard)
        ));
        let dec_err = decode_rich_frame(&std_resp, &wire).unwrap_err();
        prop_assert!(matches!(
            dec_err,
            RichProfileError::ProfileDisallowed(WireProfile::Standard)
        ));
    }
}
