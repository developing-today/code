//! Cross-module property-based tests for `id-sync` `wire_frame` and
//! `server_profile` (Run 57, `Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    NegotiationConfig, ProfileSession, SessionRole, WireProfile,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, ChunkReassembler,
    DEFAULT_MAX_CURSOR_LIMIT, FlowController, GpuCommitLedger, ReassemblerLimits,
    ServerProfileError, StreamingCursor, chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

fn negotiated_session(profile: WireProfile) -> id_sync::profile_negotiation::NegotiatedSession {
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [7; 16]).unwrap();
    srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap().0
}

proptest! {
    #[test]
    fn frame_v1_canonical_roundtrip_and_carrier_wrap_unwrap(
        minor in any::<u16>(),
        kind_idx in 0_u16..=6,
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in proptest::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_type in 1_u16..=u16::MAX,
        ext_val in proptest::collection::vec(any::<u8>(), 0..32),
        payload in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        let kind = FrameKind::from_wire(kind_idx).unwrap();
        prop_assert_eq!(kind.wire(), kind_idx);

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind: kind_idx,
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_type, ext_val.clone())],
            payload,
        };
        let encoded = frame.encode().unwrap();
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.clone(), frame);
        prop_assert_eq!(decoded.endpoint_kind(), Ok(kind));
        prop_assert_eq!(decoded.extension(ext_type), Ok(Some(ext_val.as_slice())));

        // Trailing bytes are rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0x00);
        prop_assert_eq!(FrameV1::decode(&with_trailing), Err(FrameError::Trailing(1)));

        // Truncated bytes are rejected.
        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert!(FrameV1::decode(truncated).is_err());

        // Carrier wrap/unwrap round-trips across all 4 classes.
        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
            carrier::CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(unwrapped, encoded.as_slice());
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_and_bad_major(
        bad_major in (SCHEMA_MAJOR + 1)..=u16::MAX,
        unknown_kind in 7_u16..=u16::MAX,
    ) {
        prop_assert_eq!(FrameKind::from_wire(unknown_kind), None);
        let bad_major_frame = FrameV1 {
            major: bad_major,
            minor: 0,
            kind: 2,
            flags: 0,
            sender: [0; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![],
            payload: vec![],
        };
        let encoded = bad_major_frame.encode().expect("encode is structural only");
        let err = FrameV1::decode(&encoded).unwrap_err();
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);

        let reserved_ext = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: 2,
            flags: 0,
            sender: [0; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![(0x0000, vec![1, 2, 3])],
            payload: vec![],
        };
        prop_assert_eq!(reserved_ext.encode(), Err(FrameError::ReservedExtension));
    }

    #[test]
    fn chunk_header_canonical_roundtrip_and_reassembly(
        data in proptest::collection::vec(any::<u8>(), 1..4096),
        max_chunk in 64_usize..1024,
        stream_id in 1_u64..10_000,
        start_seq in 0_u64..10_000,
    ) {
        let server = negotiated_session(WireProfile::Server);
        let thin = negotiated_session(WireProfile::Thin);

        // Thin profile disallows chunking.
        prop_assert!(matches!(
            chunk_payload(&thin, [1; 32], None, stream_id, start_seq, 100, &data, max_chunk),
            Err(ServerProfileError::ProfileDisallowed(WireProfile::Thin))
        ));

        let frames = chunk_payload(&server, [1; 32], Some([2; 32]), stream_id, start_seq, 100, &data, max_chunk).unwrap();
        prop_assert!(!frames.is_empty());

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for frame in frames.iter().rev() {
            if let Some(res) = reassembler.ingest_frame(frame, 100).unwrap() {
                completed = Some(res);
            }
        }
        let reassembled = completed.unwrap();
        prop_assert_eq!(reassembled.stream_id, stream_id);
        prop_assert_eq!(reassembled.data, data.as_slice());
        prop_assert_eq!(reassembled.blake3_digest, *blake3::hash(&data).as_bytes());
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
    }

    #[test]
    fn chunk_header_encode_decode_roundtrip(
        stream_id in any::<u64>(),
        total_chunks in 1_u32..1000,
        chunk_idx_raw in any::<u32>(),
        total_bytes in 1_u64..10_000_000,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index: chunk_idx_raw % total_chunks,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let bytes = header.encode_canonical().unwrap();
        let decoded = ChunkHeader::decode_canonical(&bytes).unwrap();
        prop_assert_eq!(decoded, header);
    }

    #[test]
    fn flow_controller_credit_conservation_and_pause(
        stream_id in any::<u64>(),
        max_window in 100_u64..100_000,
        init_frac in 0_u64..=100,
        consume_amt in 1_u64..50_000,
        grant_amt in 0_u64..50_000,
    ) {
        let initial = (max_window * init_frac) / 100;
        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();
        prop_assert_eq!(fc.total_granted(), fc.available_credit() + fc.total_consumed());

        let res = fc.try_consume(consume_amt);
        if consume_amt <= initial {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(matches!(res, Err(ServerProfileError::WindowExhausted { .. })), "expected Err");
        }
        prop_assert_eq!(fc.total_granted(), fc.available_credit() + fc.total_consumed());

        // Pausing blocks any consume.
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        })
        .unwrap();
        prop_assert!(fc.is_paused());
        prop_assert_eq!(fc.try_consume(1), Err(ServerProfileError::Paused { stream_id }));

        // Unpausing with bounded grant respects max_window.
        let credit = BackpressureCredit {
            stream_id,
            grant_bytes: grant_amt,
            pause: false,
        };
        let available_before = fc.available_credit();
        let apply_res = fc.apply_credit(&credit);
        if available_before.saturating_add(grant_amt) <= max_window {
            prop_assert!(apply_res.is_ok());
            prop_assert!(!fc.is_paused());
        } else {
            prop_assert!(matches!(apply_res, Err(ServerProfileError::InvalidBackpressure(_))));
        }
        prop_assert_eq!(fc.total_granted(), fc.available_credit() + fc.total_consumed());
    }

    #[test]
    fn bulk_sync_session_and_gpu_commit_ledger_monotonicity(
        epoch in 1_u64..100,
        snap_seq in 0_u64..10_000,
        delta_len in 0_u64..500,
        cursor_id in 1_u64..1000,
        token in any::<[u8; 32]>(),
        limit in 1_u32..=DEFAULT_MAX_CURSOR_LIMIT,
        total_items in 1_u64..5000,
        worker_seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        seq1 in 1_u64..10_000,
        seq_step in 1_u64..1000,
    ) {
        let mut session = BulkSyncSession::new(DEFAULT_MAX_CURSOR_LIMIT);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);
        prop_assert!(session.apply_delta(epoch, snap_seq, snap_seq + delta_len).is_err());

        session.apply_snapshot(epoch, snap_seq).unwrap();
        prop_assert_eq!(session.state(), BulkSyncState::Synced { epoch, head_seq: snap_seq });

        let next_seq = snap_seq + delta_len;
        session.apply_delta(epoch, snap_seq, next_seq).unwrap();
        prop_assert_eq!(session.state(), BulkSyncState::Synced { epoch, head_seq: next_seq });

        let cursor = StreamingCursor {
            cursor_id,
            token,
            frontier_seq: next_seq,
            offset: 0,
            limit,
            has_more: total_items > u64::from(limit),
        };
        session.open_cursor(cursor).unwrap();
        let advanced = session.advance_cursor(cursor_id, token, 0, limit, total_items).unwrap();
        prop_assert_eq!(advanced.offset, u64::from(limit).min(total_items));

        // GPU commit signing, verification, and strict sequence monotonicity.
        let key = SigningKey::from_bytes(&worker_seed);
        let c1 = sign_gpu_commit(&key, work_id, job_digest, output_digest, epoch, seq1, 1000).unwrap();
        prop_assert_eq!(verify_gpu_commit(&c1), Ok(()));

        let mut ledger = GpuCommitLedger::new();
        prop_assert_eq!(ledger.admit(&c1), Ok(()));
        // Replaying same seq is rejected.
        prop_assert!(ledger.admit(&c1).is_err());

        let c2 = sign_gpu_commit(&key, work_id.wrapping_add(1), job_digest, output_digest, epoch, seq1 + seq_step, 1001).unwrap();
        prop_assert_eq!(ledger.admit(&c2), Ok(()));

        // Tampering output_digest invalidates signature.
        let mut tampered = c2;
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());
    }
}
