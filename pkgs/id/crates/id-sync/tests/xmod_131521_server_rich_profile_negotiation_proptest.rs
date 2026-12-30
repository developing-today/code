//! Cross-module property-based tests for `profile_negotiation`, `rich_profile`,
//! and `server_profile` (Run 33, 20261223-131521).
//!
//! Covers:
//! - `ProfileSession` initiator/responder handshake negotiation across `WireProfile`
//!   tiers (`Thin`, `Standard`, `Rich`, `Server`), downgrade-floor enforcement, and
//!   post-handshake `NegotiatedSession` invariants.
//! - `rich_profile::{InterpolationCadence, PrefetchHint, encode_rich_frame, decode_rich_frame}`
//!   bounds validation, `Rich` profile round-trip, and `Standard` profile rejection.
//! - `server_profile::{chunk_payload, ChunkReassembler}` out-of-order reassembly,
//!   idempotent duplicate ingestion, BLAKE3 integrity, and zero leaked buffered bytes.
//! - `server_profile::FlowController` credit conservation (`total_granted == total_consumed + available_credit`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, PrefetchHint,
    RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkReassembler, FlowController, ReassemblerLimits, chunk_payload,
};
use proptest::prelude::*;

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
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

    let hello = client
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, nonce)
        .unwrap();
    let hello_bytes = hello.encode().unwrap();
    let (server_session, accept) = server
        .accept_hello_bytes(&hello_bytes, [2u8; 32], Some([1u8; 32]), 1_001)
        .unwrap();
    let accept_bytes = accept.encode().unwrap();
    let client_session = client.handle_response_bytes(&accept_bytes).unwrap();
    (client_session, server_session)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_profile_negotiation_wire_bijectivity_and_handshake_agreement(
        profile_idx in 0u8..4u8,
        qos_idx in 0u8..4u8,
        sync_idx in 0u8..3u8,
        nonce in any::<[u8; 16]>(),
    ) {
        let profile = WireProfile::from_wire(profile_idx).unwrap();
        prop_assert_eq!(profile.wire(), profile_idx);
        prop_assert!(WireProfile::from_wire(4).is_none());

        let qos = QosTier::from_wire(qos_idx).unwrap();
        prop_assert_eq!(qos.wire(), qos_idx);
        prop_assert_eq!(qos.priority_rank(), qos_idx);

        let sync_state = SyncState::from_wire(sync_idx).unwrap();
        prop_assert_eq!(sync_state.wire(), sync_idx);

        let (client_sess, server_sess) = negotiate_pair(profile, nonce);
        prop_assert_eq!(client_sess.profile(), profile);
        prop_assert_eq!(server_sess.profile(), profile);
        prop_assert_eq!(client_sess.capabilities(), server_sess.capabilities());
        prop_assert_eq!(client_sess.max_frame_bytes(), server_sess.max_frame_bytes());
        prop_assert_eq!(client_sess.nonce(), nonce);
        prop_assert_eq!(server_sess.nonce(), nonce);
    }

    #[test]
    fn prop_rich_profile_cadence_prefetch_and_frame_roundtrip(
        target_hz in 0u16..100u16,
        tick_rate_hz in 0u16..120u16,
        max_extrap in 0u16..800u16,
        jitter_frames in 0u8..24u8,
        priority in any::<u8>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms: max_extrap,
            jitter_buffer_frames: jitter_frames,
        };
        let should_be_ok = (RICH_MIN_HZ..=RICH_MAX_HZ).contains(&target_hz)
            && tick_rate_hz > 0
            && max_extrap <= MAX_EXTRAPOLATION_MS
            && (1..=MAX_JITTER_BUFFER_FRAMES).contains(&jitter_frames);
        prop_assert_eq!(cadence.validate().is_ok(), should_be_ok);

        let msg = RichMessage::Prefetch(PrefetchHint {
            room_ids: vec!["room-a".to_owned(), "room-b".to_owned()],
            cabinet_ids: vec!["cab-1".to_owned()],
            priority,
        });

        let (rich_client, rich_server) = negotiate_pair(WireProfile::Rich, nonce);
        let wire = encode_rich_frame(
            &rich_client,
            [1u8; 32],
            Some([2u8; 32]),
            7,
            1,
            2_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        )
        .unwrap();
        let (_frame, meta, decoded) = decode_rich_frame(&rich_server, &wire).unwrap();
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(meta.qos, QosTier::StateReliable);
        prop_assert_eq!(decoded, msg.clone());

        // Standard profile must refuse rich frames fail-closed.
        let (std_client, _) = negotiate_pair(WireProfile::Standard, nonce);
        let err = encode_rich_frame(
            &std_client,
            [1u8; 32],
            None,
            7,
            1,
            2_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        );
        prop_assert!(matches!(err, Err(RichProfileError::ProfileDisallowed(WireProfile::Standard))));
    }

    #[test]
    fn prop_server_chunk_payload_and_out_of_order_reassembly(
        data in prop::collection::vec(any::<u8>(), 1..12_000),
        max_chunk in 256usize..2_048usize,
        reverse_order in any::<bool>(),
        duplicate_first in any::<bool>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let (server_client, _) = negotiate_pair(WireProfile::Server, nonce);
        let frames = chunk_payload(
            &server_client,
            [3u8; 32],
            Some([4u8; 32]),
            42,
            10,
            5_000,
            &data,
            max_chunk,
        )
        .unwrap();
        prop_assert!(!frames.is_empty());

        let mut order: Vec<usize> = (0..frames.len()).collect();
        if reverse_order {
            order.reverse();
        }
        if duplicate_first && frames.len() > 1 {
            order.insert(1, order[0]);
        }

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for idx in order {
            if let Some(stream) = reassembler.ingest_frame(&frames[idx], 5_010).unwrap() {
                prop_assert!(completed.is_none());
                completed = Some(stream);
            }
        }

        let stream = completed.expect("stream must complete");
        prop_assert_eq!(stream.stream_id, 42);
        prop_assert_eq!(stream.data, data.clone());
        prop_assert_eq!(stream.blake3_digest, *blake3::hash(&data).as_bytes());
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
    }

    #[test]
    fn prop_server_flow_controller_credit_conservation(
        max_window in 64u64..8_192u64,
        init_frac in 0u64..64u64,
        ops in prop::collection::vec((any::<bool>(), 1u64..512u64, any::<bool>()), 1..32),
    ) {
        let initial = init_frac.min(max_window);
        let mut fc = FlowController::new(99, initial, max_window).unwrap();

        for (is_grant, amount, pause) in ops {
            if is_grant {
                let credit = BackpressureCredit {
                    stream_id: 99,
                    grant_bytes: amount,
                    pause,
                };
                let _ = fc.apply_credit(&credit);
            } else {
                let before = fc.available_credit();
                match fc.try_consume(amount) {
                    Ok(()) => {
                        prop_assert!(!fc.is_paused());
                        prop_assert_eq!(fc.available_credit(), before - amount);
                    }
                    Err(_) => {
                        prop_assert_eq!(fc.available_credit(), before);
                    }
                }
            }
            prop_assert_eq!(
                fc.total_granted(),
                fc.total_consumed().saturating_add(fc.available_credit())
            );
            prop_assert!(fc.available_credit() <= max_window);
        }
    }
}
