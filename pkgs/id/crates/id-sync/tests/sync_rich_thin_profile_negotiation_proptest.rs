//! Cross-module property-based tests for `rich_profile`, `thin_codec`,
//! `profile_negotiation`, and `wire_frame` (`Refs #27689`, `Refs #5808`,
//! `Refs #21548`, `Refs #4406`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, PrefetchHint,
    RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::{
    FrameV1,
    carrier::{CarrierClass, unwrap as unwrap_carrier, wrap as wrap_carrier},
};
use proptest::prelude::*;

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
) -> (NegotiatedSession, NegotiatedSession) {
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(client_profile),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1u8; 32], None, 100, nonce).unwrap();
    let (srv_active, accept_frame) = srv
        .accept_hello_frame(&hello, [2u8; 32], None, 101)
        .unwrap();
    let cli_active = cli.handle_response_frame(&accept_frame).unwrap();
    (cli_active, srv_active)
}

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn arb_carrier_class() -> impl Strategy<Value = CarrierClass> {
    prop_oneof![
        Just(CarrierClass::Stream),
        Just(CarrierClass::Message),
        Just(CarrierClass::Text),
        Just(CarrierClass::IdBundle),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn profile_negotiation_handshake_agrees_on_profile_caps_and_nonce(
        profile in arb_profile(),
        nonce in any::<[u8; 16]>(),
    ) {
        let (cli, srv) = negotiate_pair(profile, nonce);
        prop_assert_eq!(cli.profile(), profile);
        prop_assert_eq!(srv.profile(), profile);
        prop_assert_eq!(cli.capabilities(), srv.capabilities());
        prop_assert_eq!(cli.max_frame_bytes(), srv.max_frame_bytes());
        prop_assert_eq!(cli.nonce(), nonce);
        prop_assert_eq!(srv.nonce(), nonce);
    }

    #[test]
    fn rich_profile_roundtrips_on_rich_or_server_and_refuses_thin(
        room_id in "[a-z0-9_-]{1,24}",
        epoch in 0u64..1000u64,
        base_seq in 0u64..10_000u64,
        delta_seq in 0u64..10_000u64,
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=120u16,
        max_extrap_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        entity_count in 0u32..500u32,
        payload in prop::collection::vec(any::<u8>(), 0..512),
        sync_state in arb_sync_state(),
        use_server in any::<bool>(),
    ) {
        let profile = if use_server {
            WireProfile::Server
        } else {
            WireProfile::Rich
        };
        let (cli, srv) = negotiate_pair(profile, [7u8; 16]);
        let (thin_cli, _) = negotiate_pair(WireProfile::Thin, [8u8; 16]);

        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms: max_extrap_ms,
            jitter_buffer_frames: jitter_frames,
        };
        let env = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            base_seq + delta_seq,
            delta_seq == 0,
            sync_state,
            cadence,
            entity_count,
            payload,
        )
        .unwrap();
        let msg = RichMessage::Replica(env);

        let wire = encode_rich_frame(
            &cli,
            [0x11; 32],
            Some([0x22; 32]),
            1,
            42,
            1_700_000_000_000,
            QosTier::StateReliable,
            sync_state,
            Some(InterestScope::SingleRoom(room_id)),
            &msg,
        )
        .unwrap();

        let (frame, meta, decoded) = decode_rich_frame(&srv, &wire).unwrap();
        prop_assert_eq!(frame.sequence, 42);
        prop_assert_eq!(meta.profile, profile);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded.clone(), msg);

        // Thin negotiated session must refuse both encoding and decoding RichMessage.
        let thin_enc = encode_rich_frame(
            &thin_cli,
            [0x11; 32],
            None,
            1,
            42,
            1_700_000_000_000,
            QosTier::StateReliable,
            sync_state,
            None,
            &decoded,
        );
        prop_assert!(matches!(
            thin_enc,
            Err(RichProfileError::ProfileDisallowed(WireProfile::Thin))
        ));
        let thin_dec = decode_rich_frame(&thin_cli, &wire);
        prop_assert!(matches!(
            thin_dec,
            Err(RichProfileError::ProfileDisallowed(WireProfile::Thin))
        ));
    }

    #[test]
    fn rich_replica_tampered_digest_and_inverted_seq_rejected(
        room_id in "[a-z0-9_-]{1,16}",
        base_seq in 1u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in 0usize..32usize,
    ) {
        let cadence = InterpolationCadence {
            target_hz: RICH_MIN_HZ,
            tick_rate_hz: 60,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        let mut env = RichReplicaEnvelope::new(
            room_id,
            1,
            base_seq,
            base_seq,
            true,
            SyncState::Live,
            cadence,
            1,
            payload,
        )
        .unwrap();

        // Corrupting BLAKE3 digest fails validation.
        env.payload_blake3[flip_idx] ^= 0x01;
        prop_assert!(env.validate().is_err());

        // Restoring digest but inverting head_seq < base_seq also fails validation.
        env.payload_blake3[flip_idx] ^= 0x01;
        env.head_seq = base_seq - 1;
        prop_assert!(env.validate().is_err());
    }

    #[test]
    fn thin_codec_roundtrip_and_bulk_backfill_forbidden(
        room_id in "[a-z0-9_-]{1,20}",
        epoch in 0u64..10_000u64,
        head_seq in 0u64..100_000u64,
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        carrier in arb_carrier_class(),
    ) {
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };

        let bytes = encode_thin_frame(
            [0x33; 32],
            7,
            9,
            1_700_000_000_000,
            qos,
            sync_state,
            &msg,
        )
        .unwrap();
        prop_assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);

        // Wrapping and unwrapping through any WireFrame carrier class preserves exact bytes.
        let wrapped = wrap_carrier(carrier, &bytes).unwrap();
        let unwrapped = unwrap_carrier(carrier, &wrapped).unwrap();
        prop_assert_eq!(unwrapped.as_slice(), bytes.as_slice());

        let (frame, meta, decoded) = decode_thin_frame(&unwrapped).unwrap();
        prop_assert_eq!(frame.stream_id, 7);
        prop_assert_eq!(frame.sequence, 9);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded.clone(), msg);

        // BulkBackfill QoS is unconditionally rejected by Thin profile.
        let bulk = encode_thin_frame(
            [0x33; 32],
            7,
            9,
            1_700_000_000_000,
            QosTier::BulkBackfill,
            sync_state,
            &decoded,
        );
        prop_assert!(bulk.is_err());

        // Truncating the encoded FrameV1 fails closed.
        let truncated = &bytes[..bytes.len() - 1];
        prop_assert!(FrameV1::decode(truncated).is_err());
    }

    #[test]
    fn rich_prefetch_hint_roundtrips_on_rich_session(
        rooms in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=4),
        cabinets in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=4),
        priority in any::<u8>(),
    ) {
        let (cli, srv) = negotiate_pair(WireProfile::Rich, [9u8; 16]);
        // Production PrefetchHint::validate rejects duplicate ids
        // (rich_profile.rs validate_unique_ids); dedupe the generated lists.
        let mut rooms = rooms;
        rooms.sort();
        rooms.dedup();
        let mut cabinets = cabinets;
        cabinets.sort();
        cabinets.dedup();
        let hint = PrefetchHint {
            room_ids: rooms,
            cabinet_ids: cabinets,
            priority,
        };
        let msg = RichMessage::Prefetch(hint);
        let wire = encode_rich_frame(
            &cli,
            [0x44; 32],
            None,
            2,
            1,
            1_700_000_000_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        )
        .unwrap();
        let (_, _, decoded) = decode_rich_frame(&srv, &wire).unwrap();
        prop_assert_eq!(decoded, msg);
    }
}
