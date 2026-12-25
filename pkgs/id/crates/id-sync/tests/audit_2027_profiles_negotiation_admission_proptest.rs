#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `profile_negotiation`,
//! `rich_profile`, `server_profile`, and `admission` in `id-sync`.
//!
//! Covers wire enum bijections, initiator/responder handshake agreement,
//! canonical `InterestScope` round-trips, `InterpolationCadence` and
//! `RichReplicaEnvelope` digest checks, out-of-order chunk reassembly,
//! `FlowController` credit conservation, and `GpuWorkCommit` signing/replay.

use ed25519_dalek::SigningKey;
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, InterestScope, MAX_ROOM_ID_LEN, NegotiatedSession, NegotiationConfig,
    ProfileSession, QosTier, SessionRole, SyncState, WireProfile, validate_room_id,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, RICH_MAX_HZ,
    RICH_MIN_HZ, RichReplicaEnvelope,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkReassembler, FlowController, GpuCommitLedger, ReassemblerLimits,
    chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn profile_strategy() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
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
    let hello = client.start_hello([1_u8; 32], None, ts_ms, nonce).unwrap();
    let hello_bytes = hello.encode().unwrap();
    let (server_session, accept) = server
        .accept_hello_bytes(&hello_bytes, [2_u8; 32], None, ts_ms.saturating_add(1))
        .unwrap();
    let accept_bytes = accept.encode().unwrap();
    let client_session = client.handle_response_bytes(&accept_bytes).unwrap();
    (client_session, server_session)
}

proptest! {
    #[test]
    fn prop_profile_handshake_agrees_on_profile_caps_and_nonce(
        profile in profile_strategy(),
        nonce in any::<[u8; 16]>(),
        ts_ms in any::<u64>(),
    ) {
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
        let (client_s, server_s) = negotiate_pair(profile, nonce, ts_ms);
        prop_assert_eq!(client_s.profile(), profile);
        prop_assert_eq!(server_s.profile(), profile);
        prop_assert_eq!(client_s.capabilities(), server_s.capabilities());
        prop_assert_eq!(client_s.capabilities() & !CAP_KNOWN_MASK, 0);
        prop_assert_eq!(client_s.max_frame_bytes(), server_s.max_frame_bytes());
        prop_assert_eq!(client_s.nonce(), nonce);
        prop_assert_eq!(server_s.nonce(), nonce);
    }

    #[test]
    fn prop_wire_enums_and_interest_scope_roundtrip(
        raw in any::<u8>(),
        room in "[a-zA-Z0-9_-]{1,32}",
    ) {
        if let Some(p) = WireProfile::from_wire(raw) {
            prop_assert_eq!(p.wire(), raw);
        }
        if let Some(q) = QosTier::from_wire(raw) {
            prop_assert_eq!(q.wire(), raw);
        }
        if let Some(s) = SyncState::from_wire(raw) {
            prop_assert_eq!(s.wire(), raw);
        }

        prop_assert!(validate_room_id(&room).is_ok());
        prop_assert!(validate_room_id("").is_err());
        prop_assert!(validate_room_id(&"a".repeat(MAX_ROOM_ID_LEN + 1)).is_err());

        let scope = InterestScope::SingleRoom(room);
        prop_assert!(scope.validate_for_profile(WireProfile::Thin).is_ok());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());

        let encoded = scope.encode_canonical()?;
        let decoded = InterestScope::decode_canonical(&encoded)?;
        prop_assert_eq!(decoded, scope);
    }

    #[test]
    fn prop_rich_profile_cadence_and_replica_envelope_integrity(
        room in "[a-zA-Z0-9_-]{1,24}",
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1_u16..=240_u16,
        max_extrapolation_ms in 0_u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1_u8..=MAX_JITTER_BUFFER_FRAMES,
        base_seq in 0_u64..10_000_u64,
        delta in 0_u64..500_u64,
        payload in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in 0_usize..256_usize,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());
        prop_assert!(cadence.frame_interval_ms() > 0.0);

        let mut env = RichReplicaEnvelope::new(
            room,
            1,
            base_seq,
            base_seq + delta,
            false,
            SyncState::Live,
            cadence,
            4,
            payload,
        )?;
        prop_assert_eq!(env.sync_state_enum(), Some(SyncState::Live));
        prop_assert!(env.validate().is_ok());

        // Mutating any payload byte must invalidate the blake3 digest check.
        let idx = flip_idx % env.payload.len();
        env.payload[idx] ^= 0xFF;
        prop_assert!(env.validate().is_err());
    }

    #[test]
    fn prop_server_profile_out_of_order_chunk_reassembly_and_flow_control(
        nonce in any::<[u8; 16]>(),
        stream_id in 1_u64..10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..16_384),
        chunk_size in 256_usize..2048_usize,
        max_window in 64_u64..4096_u64,
        consume_a in 1_u64..2048_u64,
    ) {
        let (server_session, _) = negotiate_pair(WireProfile::Server, nonce, 1_000);
        let mut frames = chunk_payload(
            &server_session,
            [3_u8; 32],
            None,
            stream_id,
            1,
            1_000,
            &payload,
            chunk_size,
        )?;
        prop_assert!(!frames.is_empty());

        // Reverse chunk order to exercise out-of-order reassembly.
        frames.reverse();
        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for frame in &frames {
            if let Some(stream) = reassembler.ingest_frame(frame, 1_005)? {
                completed = Some(stream);
            }
        }
        let stream = completed.expect("all chunks ingested must complete stream");
        prop_assert_eq!(stream.stream_id, stream_id);
        prop_assert_eq!(stream.data, payload);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);

        // FlowController credit conservation and pause enforcement.
        let initial = max_window / 2;
        let mut fc = FlowController::new(stream_id, initial, max_window)?;
        let take = consume_a.min(initial);
        if take > 0 {
            prop_assert!(fc.try_consume(take).is_ok());
        }
        prop_assert_eq!(fc.total_granted(), fc.total_consumed() + fc.available_credit());

        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        })?;
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());
    }

    #[test]
    fn prop_server_profile_gpu_commit_sign_verify_and_replay_reject(
        seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in any::<u64>(),
        result_seq in any::<u64>(),
        ts_ms in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let commit = sign_gpu_commit(
            &sk,
            work_id,
            job_digest,
            output_digest,
            base_epoch,
            result_seq,
            ts_ms,
        )?;
        prop_assert!(verify_gpu_commit(&commit).is_ok());

        let mut tampered = commit.clone();
        tampered.output_digest[0] ^= 0x80;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&commit).is_ok());
        prop_assert!(ledger.admit(&commit).is_err());
    }
}
