#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `wire_frame`, `profile_negotiation`,
//! and `server_profile`.
//!
//! Run 16 (`2026-12-22T22:25:25Z`), Refs #5808, #21548.

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkReassembler, FlowController, GpuCommitLedger, ReassemblerLimits,
    ServerProfileError, chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

proptest! {
    #[test]
    fn wire_frame_v1_roundtrips_canonically_and_rejects_malformed(
        minor in any::<u16>(),
        kind in any::<u16>(),
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in proptest::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_type in 1u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        trailing in any::<u8>(),
    ) {
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind,
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_type, ext_val)],
            payload,
        };
        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, frame.clone());

        // Trailing byte must fail with FrameError::TrailingBytes.
        let mut extra = encoded;
        extra.push(trailing);
        prop_assert!(matches!(FrameV1::decode(&extra), Err(FrameError::Trailing(_))), "expected Trailing");

        // Reserved extension type 0x0000 is refused on encode.
        let mut reserved = frame;
        reserved.extensions.push((0, vec![1, 2]));
        prop_assert_eq!(reserved.encode(), Err(FrameError::ReservedExtension));

        // FrameKind wire round-trip on valid range 0..=6.
        for w in 0u16..=6u16 {
            let fk = FrameKind::from_wire(w).unwrap();
            prop_assert_eq!(fk.wire(), w);
        }
        prop_assert_eq!(FrameKind::from_wire(7), None);
    }

    #[test]
    fn profile_negotiation_wire_bijections_and_interest_scope_guards(
        byte in any::<u8>(),
        nonce in any::<[u8; 16]>(),
        sender in any::<[u8; 32]>(),
        responder_id in any::<[u8; 32]>(),
        ts in 1_000u64..100_000u64,
    ) {
        match WireProfile::from_wire(byte) {
            Some(p) => prop_assert_eq!(p.wire(), byte),
            None => prop_assert!(byte > 3),
        }
        match QosTier::from_wire(byte) {
            Some(q) => prop_assert_eq!(q.wire(), byte),
            None => prop_assert!(byte > 3),
        }
        match SyncState::from_wire(byte) {
            Some(s) => prop_assert_eq!(s.wire(), byte),
            None => prop_assert!(byte > 2),
        }

        // Frame byte limits strictly increase across profiles.
        prop_assert!(WireProfile::Thin.limits().max_frame_bytes < WireProfile::Standard.limits().max_frame_bytes);
        prop_assert!(WireProfile::Standard.limits().max_frame_bytes < WireProfile::Rich.limits().max_frame_bytes);
        prop_assert!(WireProfile::Rich.limits().max_frame_bytes < WireProfile::Server.limits().max_frame_bytes);

        // Thin profile forbids Global and multi-room InterestScope.
        prop_assert!(InterestScope::SingleRoom("room-1".to_owned()).validate_for_profile(WireProfile::Thin).is_ok());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Rooms(vec!["room-1".to_owned()]).validate_for_profile(WireProfile::Thin).is_err());

        // Handshake negotiates Server profile cleanly.
        let mut init = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(WireProfile::Server),
            false,
        )
        .unwrap();
        let mut resp = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::for_profile(WireProfile::Server),
            false,
        )
        .unwrap();
        let hello = init.start_hello(sender, Some(responder_id), ts, nonce).unwrap();
        let (session, _accept) = resp
            .accept_hello_frame(&hello, responder_id, Some(sender), ts + 1)
            .unwrap();
        prop_assert_eq!(session.profile(), WireProfile::Server);
    }

    #[test]
    fn server_profile_chunk_reassembly_flow_control_and_gpu_commit_ledger(
        data in prop::collection::vec(any::<u8>(), 1..4096),
        max_chunk in 64usize..512usize,
        stream_id in 1u64..1_000u64,
        max_window in 512u64..4096u64,
        consume_a in 1u64..256u64,
        worker_seed in 1u8..100u8,
        seq1 in 1u64..500u64,
        seq_delta in 1u64..100u64,
    ) {
        let sender = [1u8; 32];
        let responder_id = [2u8; 32];
        let mut init = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(WireProfile::Server),
            false,
        )
        .unwrap();
        let mut resp = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::for_profile(WireProfile::Server),
            false,
        )
        .unwrap();
        let hello = init.start_hello(sender, Some(responder_id), 1_000, [7u8; 16]).unwrap();
        let (session, _) = resp
            .accept_hello_frame(&hello, responder_id, Some(sender), 1_001)
            .unwrap();

        let frames = chunk_payload(&session, sender, Some(responder_id), stream_id, 1, 1_002, &data, max_chunk).unwrap();
        prop_assert!(!frames.is_empty());

        // Reassemble in reverse order to verify out-of-order reassembly.
        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut finished = None;
        for f in frames.iter().rev() {
            if let Some(done) = reassembler.ingest_frame(f, 1_010).unwrap() {
                finished = Some(done);
            }
        }
        let done = finished.expect("all chunks ingested");
        prop_assert_eq!(done.data, data);

        // FlowController credit conservation & pause enforcement.
        let mut fc = FlowController::new(stream_id, max_window, max_window).unwrap();
        fc.try_consume(consume_a).unwrap();
        prop_assert_eq!(fc.available_credit() + fc.total_consumed(), fc.total_granted());
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: consume_a,
            pause: true,
        })
        .unwrap();
        prop_assert!(fc.is_paused());
        prop_assert!(matches!(fc.try_consume(1), Err(ServerProfileError::Paused { .. })), "expected Paused");

        // GPU commit signing, verification, and strictly monotonic ledger.
        let key = SigningKey::from_bytes(&[worker_seed; 32]);
        let c1 = sign_gpu_commit(&key, 1, [10u8; 32], [20u8; 32], 1, seq1, 2_000).unwrap();
        let c2 = sign_gpu_commit(&key, 2, [11u8; 32], [21u8; 32], 1, seq1 + seq_delta, 2_001).unwrap();
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        let mut tampered = c1.clone();
        tampered.output_digest[0] ^= 0xff;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        prop_assert!(ledger.admit(&c1).is_err()); // replay/non-advancing seq refused
        prop_assert!(ledger.admit(&c2).is_ok());
    }
}
