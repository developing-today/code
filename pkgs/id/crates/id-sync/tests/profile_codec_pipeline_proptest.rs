#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering the wire profile negotiation,
//! thin/rich codec, and server bulk chunking + flow-control pipeline.

use id_sync::profile_negotiation::{
    InterestScope, NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole,
    SessionState, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkReassembler, FlowController, ReassemblerLimits, chunk_payload,
};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, ThinMessage, decode_thin_frame,
    encode_thin_frame,
};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_qos_non_bulk() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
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
    "[a-z0-9][a-z0-9_-]{0,31}".prop_map(String::from)
}

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
    ts_ms: u64,
) -> (NegotiatedSession, NegotiatedSession) {
    let mut client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(client_profile),
        false,
    )
    .unwrap();
    let mut server = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();

    let hello_frame = client
        .start_hello([0x11; 32], Some([0x22; 32]), ts_ms, nonce)
        .unwrap();
    let hello_bytes = hello_frame.encode().unwrap();
    let (server_session, accept_frame) = server
        .accept_hello_bytes(
            &hello_bytes,
            [0x22; 32],
            Some([0x11; 32]),
            ts_ms.saturating_add(1),
        )
        .unwrap();
    let accept_bytes = accept_frame.encode().unwrap();
    let client_session = client.handle_response_bytes(&accept_bytes).unwrap();
    assert!(matches!(client.state(), SessionState::Active(_)));
    assert!(matches!(server.state(), SessionState::Active(_)));
    (client_session, server_session)
}

proptest! {
    #[test]
    fn handshake_agrees_symmetrically_across_all_wire_profiles(
        profile in arb_profile(),
        nonce in any::<[u8; 16]>(),
        ts_ms in any::<u64>(),
    ) {
        let (client_s, server_s) = negotiate_pair(profile, nonce, ts_ms);
        prop_assert_eq!(client_s.profile(), profile);
        prop_assert_eq!(server_s.profile(), profile);
        prop_assert_eq!(client_s.nonce(), nonce);
        prop_assert_eq!(server_s.nonce(), nonce);
        prop_assert_eq!(client_s.capabilities(), server_s.capabilities());
        prop_assert_eq!(client_s.max_frame_bytes(), server_s.max_frame_bytes());
        prop_assert_eq!(client_s.schema_minor(), server_s.schema_minor());
    }

    #[test]
    fn thin_codec_round_trips_and_enforces_frame_and_qos_bounds(
        room_id in arb_room_id(),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        qos in arb_qos_non_bulk(),
        sync_state in arb_sync_state(),
        stream_id in any::<u64>(),
        seq in any::<u64>(),
        ts_ms in any::<u64>(),
    ) {
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };
        let encoded = encode_thin_frame([0xAA; 32], stream_id, seq, ts_ms, qos, sync_state, &msg).unwrap();
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
        let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, seq);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, msg);

        // BulkBackfill is always rejected on Thin profile.
        let bulk_err = encode_thin_frame(
            [0xAA; 32],
            stream_id,
            seq,
            ts_ms,
            QosTier::BulkBackfill,
            sync_state,
            &ThinMessage::UnsubscribeRoom { room_id },
        );
        prop_assert!(bulk_err.is_err());
    }

    #[test]
    fn thin_display_strip_rejects_oversized_rgb565_payloads(
        room_id in arb_room_id(),
        extra in 1usize..=256,
    ) {
        let oversized = vec![0x5Au8; THIN_MAX_DISPLAY_STRIP_BYTES + extra];
        let msg = ThinMessage::DisplayStrip {
            room_id,
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 32,
            height: 16,
            rgb565_bytes: oversized,
        };
        prop_assert!(msg.validate().is_err());
    }

    #[test]
    fn rich_frame_round_trips_over_negotiated_rich_and_rejects_thin_session(
        room_id in arb_room_id(),
        epoch in any::<u64>(),
        base_seq in 0u64..10_000,
        delta in 0u64..10_000,
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=240,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        payload in prop::collection::vec(any::<u8>(), 0..512),
        nonce in any::<[u8; 16]>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        cadence.validate().unwrap();
        let head_seq = base_seq.saturating_add(delta);
        let env = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            head_seq,
            false,
            SyncState::Live,
            cadence,
            4,
            payload,
        )
        .unwrap();
        let msg = RichMessage::Replica(env);

        let (rich_client, rich_server) = negotiate_pair(WireProfile::Rich, nonce, 1_000);
        let wire = encode_rich_frame(
            &rich_client,
            [0x11; 32],
            Some([0x22; 32]),
            7,
            1,
            2_000,
            QosTier::StateReliable,
            SyncState::Live,
            Some(InterestScope::SingleRoom(room_id)),
            &msg,
        )
        .unwrap();
        let (_frame, meta, decoded) = decode_rich_frame(&rich_server, &wire).unwrap();
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(decoded, msg.clone());

        // Thin negotiated session must reject rich encoding and decoding.
        let (thin_client, _thin_server) = negotiate_pair(WireProfile::Thin, nonce, 1_000);
        prop_assert!(
            encode_rich_frame(
                &thin_client,
                [0x11; 32],
                None,
                7,
                1,
                2_000,
                QosTier::StateReliable,
                SyncState::Live,
                None,
                &msg,
            )
            .is_err()
        );
        prop_assert!(decode_rich_frame(&thin_client, &wire).is_err());
    }

    #[test]
    fn server_chunk_and_out_of_order_reassembly_preserves_bytes_and_digest(
        data in prop::collection::vec(any::<u8>(), 1..4096),
        chunk_size in 64usize..=1024,
        stream_id in 1u64..10_000,
        reverse in any::<bool>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let (server_client, _server_peer) = negotiate_pair(WireProfile::Server, nonce, 500);
        let mut frames = chunk_payload(
            &server_client,
            [0x33; 32],
            Some([0x44; 32]),
            stream_id,
            0,
            1_000,
            &data,
            chunk_size,
        )
        .unwrap();
        if reverse {
            frames.reverse();
        }
        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for frame in &frames {
            if let Some(done) = reassembler.ingest_frame(frame, 1_500).unwrap() {
                completed = Some(done);
            }
        }
        let done = completed.expect("all chunks ingested must complete stream");
        prop_assert_eq!(done.stream_id, stream_id);
        prop_assert_eq!(done.data, data);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
    }

    #[test]
    fn flow_controller_conserves_credit_under_grant_and_consume_sequences(
        stream_id in any::<u64>(),
        max_window in 128u64..=65_536,
        ops in prop::collection::vec((any::<bool>(), 1u64..=512), 1..40),
    ) {
        let initial = max_window / 2;
        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();
        for (is_grant, amount) in ops {
            if is_grant {
                let credit = BackpressureCredit {
                    stream_id,
                    grant_bytes: amount,
                    pause: false,
                };
                let _ = fc.apply_credit(&credit);
            } else {
                let _ = fc.try_consume(amount);
            }
            prop_assert!(fc.available_credit() <= max_window);
            prop_assert!(fc.total_granted() >= fc.total_consumed());
            prop_assert_eq!(
                fc.available_credit(),
                fc.total_granted() - fc.total_consumed()
            );
        }
    }
}
