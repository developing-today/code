//! Cross-module property-based tests for `profile_negotiation`, `rich_profile`,
//! and `server_profile` (Refs #5808, #27689).

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    InterestScope, NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, ChunkReassembler, FlowController, GpuCommitLedger,
    ReassemblerLimits, chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn handshake_session(profile: WireProfile, nonce: [u8; 16]) -> NegotiatedSession {
    let client_cfg = NegotiationConfig::for_profile(profile);
    let server_cfg = NegotiationConfig::server_all_profiles();
    let mut initiator = ProfileSession::new(SessionRole::Initiator, client_cfg, false)
        .expect("valid client negotiation config");
    let mut responder = ProfileSession::new(SessionRole::Responder, server_cfg, false)
        .expect("valid server negotiation config");

    let hello = initiator
        .start_hello([0x11; 32], Some([0x22; 32]), 1_000, nonce)
        .expect("start_hello succeeds");
    let hello_bytes = hello.encode().expect("hello frame encodes");

    let (_server_session, accept) = responder
        .accept_hello_bytes(&hello_bytes, [0x22; 32], Some([0x11; 32]), 1_001)
        .expect("accept_hello_bytes succeeds");
    let accept_bytes = accept.encode().expect("accept frame encodes");

    initiator
        .handle_response_bytes(&accept_bytes)
        .expect("handle_response_bytes succeeds")
}

fn room_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,24}".prop_map(|s| s)
}

proptest! {
    #[test]
    fn wire_profile_qos_and_sync_state_roundtrip(raw in any::<u8>()) {
        for profile in [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ] {
            prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        }
        if raw > WireProfile::Server.wire() {
            prop_assert_eq!(WireProfile::from_wire(raw), None);
        }

        for qos in [
            QosTier::ControlCritical,
            QosTier::StateReliable,
            QosTier::PresenceBestEffort,
            QosTier::BulkBackfill,
        ] {
            prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        }
        if raw > QosTier::BulkBackfill.wire() {
            prop_assert_eq!(QosTier::from_wire(raw), None);
        }

        for state in [SyncState::Live, SyncState::Stale, SyncState::OfflineAuthored] {
            prop_assert_eq!(SyncState::from_wire(state.wire()), Some(state));
        }
        if raw > SyncState::OfflineAuthored.wire() {
            prop_assert_eq!(SyncState::from_wire(raw), None);
        }

        prop_assert!(WireProfile::Thin.limits().max_frame_bytes < WireProfile::Standard.limits().max_frame_bytes);
        prop_assert!(WireProfile::Standard.limits().max_frame_bytes < WireProfile::Rich.limits().max_frame_bytes);
        prop_assert!(WireProfile::Rich.limits().max_frame_bytes < WireProfile::Server.limits().max_frame_bytes);
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_thin_restriction(
        room_a in room_id_strategy(),
        room_b in room_id_strategy(),
    ) {
        let single = InterestScope::SingleRoom(room_a.clone());
        let encoded_single = single.encode_canonical().expect("single room encodes");
        let decoded_single = InterestScope::decode_canonical(&encoded_single).expect("single room decodes");
        prop_assert_eq!(decoded_single, single);
        prop_assert!(InterestScope::SingleRoom(room_a.clone()).validate_for_profile(WireProfile::Thin).is_ok());

        let global = InterestScope::Global;
        let encoded_global = global.encode_canonical().expect("global encodes");
        let decoded_global = InterestScope::decode_canonical(&encoded_global).expect("global decodes");
        prop_assert_eq!(decoded_global, global);
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Rich).is_ok());

        if room_a != room_b {
            let multi = InterestScope::Rooms(vec![room_a, room_b]);
            let encoded_multi = multi.encode_canonical().expect("rooms encode");
            let decoded_multi = InterestScope::decode_canonical(&encoded_multi).expect("rooms decode");
            prop_assert_eq!(decoded_multi.clone(), multi);
            prop_assert!(decoded_multi.validate_for_profile(WireProfile::Thin).is_err());
            prop_assert!(decoded_multi.validate_for_profile(WireProfile::Standard).is_ok());
        }
    }

    #[test]
    fn rich_replica_frame_roundtrip_over_negotiated_session(
        nonce in any::<[u8; 16]>(),
        room_id in room_id_strategy(),
        epoch in any::<u64>(),
        base_seq in 0u64..10_000,
        delta in 0u64..1_000,
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=240,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let session = handshake_session(WireProfile::Rich, nonce);
        prop_assert_eq!(session.profile(), WireProfile::Rich);

        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());
        prop_assert!(cadence.frame_interval_ms() > 0.0);

        let head_seq = base_seq + delta;
        let is_snapshot = base_seq == 0;
        let env = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            SyncState::Live,
            cadence,
            entity_count,
            payload.clone(),
        )
        .expect("valid rich replica envelope");
        prop_assert_eq!(env.sync_state_enum(), Some(SyncState::Live));

        let msg = RichMessage::Replica(env.clone());
        let wire = encode_rich_frame(
            &session,
            [0x33; 32],
            Some([0x44; 32]),
            7,
            head_seq,
            2_000,
            QosTier::StateReliable,
            SyncState::Live,
            Some(InterestScope::SingleRoom(room_id)),
            &msg,
        )
        .expect("encode_rich_frame succeeds");

        let (_frame, meta, decoded) = decode_rich_frame(&session, &wire).expect("decode_rich_frame succeeds");
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(meta.qos, QosTier::StateReliable);
        prop_assert_eq!(meta.sync_state, SyncState::Live);
        prop_assert_eq!(decoded, msg);
    }

    #[test]
    fn server_profile_chunk_reassembly_is_order_independent(
        nonce in any::<[u8; 16]>(),
        stream_id in any::<u64>(),
        data in prop::collection::vec(any::<u8>(), 1..4096),
        chunk_size in 64usize..512,
        reverse_order in any::<bool>(),
    ) {
        let session = handshake_session(WireProfile::Server, nonce);
        prop_assert_eq!(session.profile(), WireProfile::Server);

        let mut frames = chunk_payload(
            &session,
            [0x55; 32],
            Some([0x66; 32]),
            stream_id,
            1,
            10_000,
            &data,
            chunk_size,
        )
        .expect("chunk_payload succeeds");

        prop_assert!(!frames.is_empty());
        if reverse_order {
            frames.reverse();
        }

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for (idx, frame) in frames.iter().enumerate() {
            let res = reassembler
                .ingest_frame(frame, 10_000 + idx as u64)
                .expect("ingest_frame succeeds");
            if let Some(stream) = res {
                prop_assert!(completed.is_none());
                completed = Some(stream);
            }
        }

        let stream = completed.expect("all chunks reassemble stream");
        prop_assert_eq!(stream.data, data);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
    }

    #[test]
    fn chunk_header_canonical_roundtrip(
        stream_id in any::<u64>(),
        total_chunks in 1u32..1000,
        chunk_index_seed in any::<u32>(),
        total_bytes in 1u64..1_000_000,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index: chunk_index_seed % total_chunks,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let bytes = header.encode_canonical().expect("ChunkHeader encodes");
        let decoded = ChunkHeader::decode_canonical(&bytes).expect("ChunkHeader decodes");
        prop_assert_eq!(decoded, header);
    }

    #[test]
    fn flow_controller_and_gpu_commit_ledger_invariants(
        stream_id in any::<u64>(),
        max_window in 1024u64..65536,
        grant in 1u64..1024,
        consume in 1u64..1024,
        key_seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in any::<u64>(),
        seq1 in 1u64..10_000,
        seq_step in 1u64..100,
    ) {
        let mut fc = FlowController::new(stream_id, 0, max_window).expect("FlowController::new succeeds");
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: grant,
            pause: false,
        })
        .expect("apply_credit succeeds");
        prop_assert_eq!(fc.available_credit(), grant);
        prop_assert!(!fc.is_paused());

        let to_consume = consume.min(grant);
        fc.try_consume(to_consume).expect("try_consume within credit succeeds");
        prop_assert_eq!(fc.total_granted(), fc.total_consumed() + fc.available_credit());

        let signing_key = SigningKey::from_bytes(&key_seed);
        let commit1 = sign_gpu_commit(
            &signing_key,
            work_id,
            job_digest,
            output_digest,
            base_epoch,
            seq1,
            50_000,
        )
        .expect("sign_gpu_commit 1 succeeds");
        prop_assert!(verify_gpu_commit(&commit1).is_ok());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&commit1).is_ok());
        // Replay of same sequence must be rejected.
        prop_assert!(ledger.admit(&commit1).is_err());

        let commit2 = sign_gpu_commit(
            &signing_key,
            work_id.wrapping_add(1),
            job_digest,
            output_digest,
            base_epoch,
            seq1 + seq_step,
            50_001,
        )
        .expect("sign_gpu_commit 2 succeeds");
        prop_assert!(ledger.admit(&commit2).is_ok());

        // Tampering output digest must fail signature verification.
        let mut tampered = commit2;
        tampered.output_digest[0] ^= 0xff;
        prop_assert!(verify_gpu_commit(&tampered).is_err());
    }
}
