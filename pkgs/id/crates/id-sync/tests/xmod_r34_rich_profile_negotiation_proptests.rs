//! Property-based tests for `profile_negotiation` and `rich_profile` (`id-sync`).
//!
//! Run 34 (2026-12-23T16:13:08Z / 2026-12-23T10:13:08-06:00, Rank 1 `3840bc6442a852d4`).
//! Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    CAP_ASSET_DESCRIPTORS, CAP_FULL_REPLICA, CAP_INTEREST_SCOPE, CAP_PREFETCH_HINTS,
    CAP_QOS_METADATA, CAP_SYNC_STATE, FrameMetadata, InterestScope, NegotiationConfig,
    NegotiationError, ProfileSession, QosTier, SessionRole, SessionState, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use id_sync::wire_frame::FrameKind;
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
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

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,24}".prop_map(String::from)
}

fn negotiate_pair(
    client_profile: WireProfile,
    sender: [u8; 32],
    responder_id: [u8; 32],
    nonce: [u8; 16],
    ts: u64,
) -> (
    id_sync::profile_negotiation::NegotiatedSession,
    id_sync::profile_negotiation::NegotiatedSession,
) {
    let client_cfg = NegotiationConfig::for_profile(client_profile);
    let server_cfg = NegotiationConfig::server_all_profiles();
    let mut initiator = ProfileSession::new(SessionRole::Initiator, client_cfg, false).unwrap();
    let mut responder = ProfileSession::new(SessionRole::Responder, server_cfg, false).unwrap();

    let hello = initiator
        .start_hello(sender, Some(responder_id), ts, nonce)
        .unwrap();
    let hello_bytes = hello.encode().unwrap();

    let (server_session, accept) = responder
        .accept_hello_bytes(
            &hello_bytes,
            responder_id,
            Some(sender),
            ts.saturating_add(1),
        )
        .unwrap();
    let accept_bytes = accept.encode().unwrap();

    let client_session = initiator.handle_response_bytes(&accept_bytes).unwrap();
    assert!(matches!(initiator.state(), SessionState::Active(_)));
    assert!(matches!(responder.state(), SessionState::Active(_)));
    (client_session, server_session)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// WireProfile, QosTier, and SyncState wire discriminators are total bijections
    /// over their valid domain and reject out-of-range wire bytes.
    #[test]
    fn wire_enum_discriminators_roundtrip_and_reject_unknown(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        bad_profile in 4_u8..=u8::MAX,
        bad_qos in 4_u8..=u8::MAX,
        bad_sync in 3_u8..=u8::MAX,
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        prop_assert_eq!(WireProfile::from_wire(bad_profile), None);

        prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        prop_assert_eq!(QosTier::from_wire(bad_qos), None);

        prop_assert_eq!(SyncState::from_wire(sync_state.wire()), Some(sync_state));
        prop_assert_eq!(SyncState::from_wire(bad_sync), None);
    }

    /// ProfileSession handshake converges both initiator and responder on the exact same
    /// profile, minor schema, capability mask, max frame bytes, and nonce; mutating
    /// the echoed nonce fails closed with `NegotiationError::NonceMismatch`.
    #[test]
    fn profile_session_handshake_symmetry_and_nonce_guard(
        profile in arb_profile(),
        sender in any::<[u8; 32]>(),
        responder_id in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        flip_idx in 0_usize..16_usize,
        ts in 1_u64..1_000_000_u64,
    ) {
        let (client, server) = negotiate_pair(profile, sender, responder_id, nonce, ts);
        prop_assert_eq!(client.profile(), profile);
        prop_assert_eq!(server.profile(), profile);
        prop_assert_eq!(client.schema_minor(), server.schema_minor());
        prop_assert_eq!(client.capabilities(), server.capabilities());
        prop_assert_eq!(client.max_frame_bytes(), server.max_frame_bytes());
        prop_assert_eq!(client.nonce(), nonce);
        prop_assert_eq!(server.nonce(), nonce);

        // Nonce mismatch must be rejected on a fresh initiator.
        let mut init2 = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        ).unwrap();
        let mut resp2 = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        ).unwrap();
        let mut alt_nonce = nonce;
        alt_nonce[flip_idx] ^= 0xFF;
        let _hello2 = init2.start_hello(sender, Some(responder_id), ts, nonce).unwrap();
        let mut rogue_init = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        ).unwrap();
        let rogue_hello = rogue_init
            .start_hello(sender, Some(responder_id), ts, alt_nonce)
            .unwrap();
        let (_s2, wrong_accept) = resp2
            .accept_hello_bytes(&rogue_hello.encode().unwrap(), responder_id, Some(sender), ts)
            .unwrap();
        let err = init2
            .handle_response_bytes(&wrong_accept.encode().unwrap())
            .unwrap_err();
        prop_assert!(matches!(err, NegotiationError::NonceMismatch));
    }

    /// InterestScope canonical encode/decode round-trips and enforces Thin single-room rules.
    #[test]
    fn interest_scope_canonical_roundtrip_and_thin_bounds(
        room_a in arb_room_id(),
        room_b in arb_room_id(),
    ) {
        let single = InterestScope::SingleRoom(room_a.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());
        let encoded = single.encode_canonical().unwrap();
        let decoded = InterestScope::decode_canonical(&encoded).unwrap();
        prop_assert_eq!(decoded, single);

        // Global is disallowed on Thin, allowed on Standard+.
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Standard).is_ok());

        if room_a != room_b {
            let multi = InterestScope::Rooms(vec![room_a, room_b]);
            prop_assert!(multi.validate_for_profile(WireProfile::Thin).is_err());
            prop_assert!(multi.validate_for_profile(WireProfile::Standard).is_ok());
            let enc_m = multi.encode_canonical().unwrap();
            prop_assert_eq!(InterestScope::decode_canonical(&enc_m).unwrap(), multi);
        }
    }

    /// NegotiatedSession frame encode/decode preserves payload and metadata across profiles.
    #[test]
    fn negotiated_session_data_frame_roundtrip(
        profile in arb_profile(),
        sync_state in arb_sync_state(),
        room in arb_room_id(),
        sender in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        stream_id in any::<u64>(),
        seq in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let (client, server) = negotiate_pair(profile, sender, [0x22; 32], nonce, 1_000);
        let meta = FrameMetadata {
            profile,
            qos: QosTier::StateReliable,
            sync_state,
            interest: Some(InterestScope::SingleRoom(room)),
        };
        let wire = client
            .encode_frame(
                FrameKind::Direct,
                0,
                sender,
                None,
                stream_id,
                seq,
                1_005,
                &meta,
                Vec::new(),
                payload.clone(),
            )
            .unwrap();
        let (decoded_frame, decoded_meta) = server.decode_frame(&wire).unwrap();
        prop_assert_eq!(decoded_frame.payload, payload);
        prop_assert_eq!(decoded_frame.stream_id, stream_id);
        prop_assert_eq!(decoded_frame.sequence, seq);
        prop_assert_eq!(decoded_meta, meta);
    }

    /// InterpolationCadence enforces the 30..=60 Hz, tick_rate > 0, extrapolation <= 500ms,
    /// and jitter_buffer 1..=16 contract.
    #[test]
    fn interpolation_cadence_validation_and_interval(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1_u16..=240_u16,
        max_extrapolation_ms in 0_u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1_u8..=MAX_JITTER_BUFFER_FRAMES,
        bad_low_hz in 0_u16..RICH_MIN_HZ,
        bad_high_hz in (RICH_MAX_HZ + 1)..=500_u16,
    ) {
        let valid = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(valid.validate().is_ok());
        let ms = valid.frame_interval_ms();
        prop_assert!(ms >= 1000.0 / f64::from(RICH_MAX_HZ) - 1e-9);
        prop_assert!(ms <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-9);

        let low = InterpolationCadence { target_hz: bad_low_hz, ..valid.clone() };
        prop_assert!(matches!(low.validate(), Err(RichProfileError::InvalidCadence(_))));

        let high = InterpolationCadence { target_hz: bad_high_hz, ..valid.clone() };
        prop_assert!(matches!(high.validate(), Err(RichProfileError::InvalidCadence(_))));

        let zero_tick = InterpolationCadence { tick_rate_hz: 0, ..valid };
        prop_assert!(matches!(zero_tick.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    /// RichReplicaEnvelope + encode_rich_frame / decode_rich_frame round-trip cleanly on
    /// Rich/Server sessions, reject digest tampering, and fail closed on Standard/Thin.
    #[test]
    fn rich_replica_envelope_roundtrip_tamper_and_profile_floor(
        use_server in any::<bool>(),
        room in arb_room_id(),
        epoch in 1_u64..1000_u64,
        base_seq in 0_u64..10_000_u64,
        delta_steps in 1_u64..100_u64,
        sync_state in arb_sync_state(),
        entity_count in 0_u32..500_u32,
        payload in prop::collection::vec(any::<u8>(), 1..256),
        sender in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 30,
            max_extrapolation_ms: 150,
            jitter_buffer_frames: 2,
        };
        let head_seq = base_seq.saturating_add(delta_steps);
        let env = RichReplicaEnvelope::new(
            room.clone(),
            epoch,
            base_seq,
            head_seq,
            false,
            sync_state,
            cadence,
            entity_count,
            payload,
        )
        .unwrap();
        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));

        // Flipping a digest bit must fail validation.
        let mut tampered = env.clone();
        tampered.payload_blake3[0] ^= 0x01;
        prop_assert!(matches!(
            tampered.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        let profile = if use_server { WireProfile::Server } else { WireProfile::Rich };
        let (client, server) = negotiate_pair(profile, sender, [0x33; 32], nonce, 2_000);
        prop_assert!(client.has_capability(CAP_FULL_REPLICA));
        prop_assert!(client.has_capability(CAP_QOS_METADATA));
        prop_assert!(client.has_capability(CAP_SYNC_STATE));
        prop_assert!(client.has_capability(CAP_INTEREST_SCOPE));

        let msg = RichMessage::Replica(env);
        let bytes = encode_rich_frame(
            &client,
            sender,
            None,
            1,
            1,
            2_010,
            QosTier::StateReliable,
            sync_state,
            Some(InterestScope::SingleRoom(room)),
            &msg,
        )
        .unwrap();
        let (_frame, _meta, decoded_msg) = decode_rich_frame(&server, &bytes).unwrap();
        prop_assert_eq!(decoded_msg.clone(), msg);

        // Standard profile must refuse rich frames.
        let (std_client, _std_server) =
            negotiate_pair(WireProfile::Standard, sender, [0x44; 32], nonce, 2_000);
        let err = encode_rich_frame(
            &std_client,
            sender,
            None,
            1,
            1,
            2_010,
            QosTier::StateReliable,
            sync_state,
            None,
            &decoded_msg,
        )
        .unwrap_err();
        prop_assert!(matches!(
            err,
            RichProfileError::ProfileDisallowed(WireProfile::Standard)
        ));
    }

    /// PrefetchHint enforces uniqueness and MAX_PREFETCH_ROOMS; AssetDescriptor enforces
    /// strict https:// scheme, MIME type/subtype, byte_len bounds, and rejects percent-encoded CRLF.
    #[test]
    fn prefetch_hint_and_asset_descriptor_invariants(
        rooms in prop::collection::btree_set(arb_room_id(), 1..=6),
        priority in any::<u8>(),
        asset_id in "[a-z0-9_-]{1,24}",
        digest in any::<[u8; 32]>(),
        byte_len in 1_u64..=MAX_ASSET_BYTES,
        immutable in any::<bool>(),
        sender in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let room_vec: Vec<String> = rooms.into_iter().collect();
        let hint = PrefetchHint {
            room_ids: room_vec.clone(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        // Duplicate room ID must be rejected.
        let mut dup_rooms = room_vec.clone();
        dup_rooms.push(room_vec[0].clone());
        let dup_hint = PrefetchHint {
            room_ids: dup_rooms,
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            dup_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        // Exceeding MAX_PREFETCH_ROOMS must be rejected.
        let too_many: Vec<String> = (0..=MAX_PREFETCH_ROOMS)
            .map(|i| format!("room-{i}"))
            .collect();
        let over_hint = PrefetchHint {
            room_ids: too_many,
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            over_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        let asset = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://cdn.example.com/assets/{asset_id}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        };
        prop_assert!(asset.validate().is_ok());

        // Non-https and double-encoded CRLF (%250d%250a) must be rejected.
        let mut http_asset = asset.clone();
        http_asset.url = format!("http://cdn.example.com/assets/{asset_id}.bin");
        prop_assert!(matches!(
            http_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut crlf_asset = asset.clone();
        crlf_asset.url = format!("https://cdn.example.com/assets/{asset_id}%250d%250a.bin");
        prop_assert!(matches!(
            crlf_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Round-trip both Prefetch and Asset messages over a Rich session.
        let (client, server) = negotiate_pair(WireProfile::Rich, sender, [0x55; 32], nonce, 3_000);
        prop_assert!(client.has_capability(CAP_PREFETCH_HINTS));
        prop_assert!(client.has_capability(CAP_ASSET_DESCRIPTORS));

        for msg in [RichMessage::Prefetch(hint), RichMessage::Asset(asset)] {
            let wire = encode_rich_frame(
                &client,
                sender,
                None,
                2,
                1,
                3_010,
                QosTier::PresenceBestEffort,
                SyncState::Live,
                None,
                &msg,
            )
            .unwrap();
            let (_f, _m, dec) = decode_rich_frame(&server, &wire).unwrap();
            prop_assert_eq!(dec, msg);
        }
    }
}
