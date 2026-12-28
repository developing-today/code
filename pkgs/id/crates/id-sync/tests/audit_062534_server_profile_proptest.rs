//! Property-based tests for `id_sync::server_profile`.
//!
//! Covers `ChunkHeader` canonical postcard round-trips and trailing-byte rejection,
//! `FlowController` credit conservation and pause/window exhaustion semantics,
//! `ChunkReassembler` out-of-order/idempotent reassembly, digest rejection, and idle
//! stream eviction, and `BulkSyncSession` initial state and snapshot transitions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::EXT_CHUNK_META;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, ChunkReassembler,
    FlowController, ReassemblerLimits, ServerProfileError,
};
use id_sync::wire_frame::{FLAG_FRAGMENTED, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn build_chunk_frames(
    sender: [u8; 32],
    stream_id: u64,
    data: &[u8],
    chunk_size: usize,
) -> Vec<FrameV1> {
    let total_chunks = u32::try_from(data.len().div_ceil(chunk_size)).unwrap();
    let total_bytes = u64::try_from(data.len()).unwrap();
    let full_blake3: [u8; 32] = *blake3::hash(data).as_bytes();

    data.chunks(chunk_size)
        .enumerate()
        .map(|(idx, slice)| {
            let chunk_index = u32::try_from(idx).unwrap();
            let header = ChunkHeader {
                stream_id,
                chunk_index,
                total_chunks,
                total_bytes,
                full_blake3,
                chunk_blake3: *blake3::hash(slice).as_bytes(),
            };
            FrameV1 {
                major: SCHEMA_MAJOR,
                minor: 0,
                kind: FrameKind::Direct.wire(),
                flags: FLAG_FRAGMENTED,
                sender,
                recipient: None,
                stream_id,
                sequence: u64::from(chunk_index),
                timestamp_ms: 1_000,
                extensions: vec![(EXT_CHUNK_META, header.encode_canonical().unwrap())],
                payload: slice.to_vec(),
            }
        })
        .collect()
}

proptest! {
    #[test]
    fn chunk_header_canonical_roundtrip_and_trailing_rejection(
        stream_id in any::<u64>(),
        chunk_index in 0u32..1024u32,
        total_chunks in 1u32..=1024u32,
        total_bytes in 1u64..=10_000_000u64,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let encoded = header.encode_canonical().unwrap();
        let decoded = ChunkHeader::decode_canonical(&encoded).unwrap();
        prop_assert_eq!(decoded, header);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&with_trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn flow_controller_conserves_credits_and_enforces_pause(
        stream_id in any::<u64>(),
        max_window in 64u64..=16_384u64,
        init_frac in 0u64..=64u64,
        consume_steps in prop::collection::vec(1u64..=512u64, 1..=12),
    ) {
        let initial = init_frac.min(max_window);
        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();

        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert!(!fc.is_paused());

        for step in consume_steps {
            let before_avail = fc.available_credit();
            let res = fc.try_consume(step);
            if step <= before_avail {
                prop_assert!(res.is_ok());
            } else {
                prop_assert!(matches!(
                    res,
                    Err(ServerProfileError::WindowExhausted { stream_id: s, .. }) if s == stream_id
                ), "expected WindowExhausted for the stream");
                let grant = (max_window - fc.available_credit()).min(step);
                if grant > 0 {
                    fc.apply_credit(&BackpressureCredit {
                        stream_id,
                        grant_bytes: grant,
                        pause: false,
                    })
                    .unwrap();
                }
            }
            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(fc.total_granted(), fc.total_consumed() + fc.available_credit());
        }

        // Wrong stream_id rejected
        let wrong_stream = stream_id.wrapping_add(1);
        prop_assert!(matches!(
            fc.apply_credit(&BackpressureCredit {
                stream_id: wrong_stream,
                grant_bytes: 0,
                pause: false,
            }),
            Err(ServerProfileError::InvalidBackpressure(_))
        ), "expected InvalidBackpressure for wrong stream");

        // Pause blocks sends even when credits exist
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        })
        .unwrap();
        prop_assert!(fc.is_paused());
        prop_assert!(matches!(
            fc.try_consume(0),
            Err(ServerProfileError::Paused { stream_id: s }) if s == stream_id
        ), "expected Paused for the stream");
    }

    #[test]
    fn chunk_reassembler_handles_reverse_order_duplicates_corruption_and_timeout(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=512),
        chunk_size in 16usize..=128usize,
    ) {
        let frames = build_chunk_frames(sender, stream_id, &payload, chunk_size);
        let expected_chunks = u32::try_from(frames.len()).unwrap();
        let expected_digest: [u8; 32] = *blake3::hash(&payload).as_bytes();

        // 1. Reverse-order ingestion + idempotent duplicate on first ingested chunk
        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for (i, frame) in frames.iter().rev().enumerate() {
            let out = reassembler.ingest_frame(frame, 1_000).unwrap();
            if i + 1 < frames.len() {
                prop_assert!(out.is_none());
                // Re-ingesting the same chunk is idempotent
                prop_assert!(reassembler.ingest_frame(frame, 1_010).unwrap().is_none());
            } else {
                completed = out;
            }
        }
        let finished = completed.unwrap();
        prop_assert_eq!(finished.stream_id, stream_id);
        prop_assert_eq!(finished.data, payload);
        prop_assert_eq!(finished.blake3_digest, expected_digest);
        prop_assert_eq!(finished.total_chunks, expected_chunks);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);

        // 2. Corrupted chunk payload fails BLAKE3 verification
        let mut bad_frame = frames[0].clone();
        bad_frame.payload[0] ^= 0xFF;
        prop_assert_eq!(
            reassembler.ingest_frame(&bad_frame, 2_000),
            Err(ServerProfileError::DigestMismatch("chunk"))
        );

        // 3. Idle incomplete stream is evicted once timeout elapses
        if frames.len() > 1 {
            let limits = ReassemblerLimits {
                stream_timeout_ms: 500,
                ..ReassemblerLimits::default()
            };
            let mut expiring = ChunkReassembler::new(limits);
            prop_assert!(expiring.ingest_frame(&frames[0], 1_000).unwrap().is_none());
            prop_assert_eq!(expiring.active_streams(), 1);
            prop_assert!(expiring.buffered_bytes() > 0);
            let evicted = expiring.evict_expired(1_500);
            prop_assert_eq!(evicted, 1);
            prop_assert_eq!(expiring.active_streams(), 0);
            prop_assert_eq!(expiring.buffered_bytes(), 0);
        }
    }

    #[test]
    fn bulk_sync_session_initial_state_and_snapshot_transition(
        max_cursor_limit in 0u32..=4096u32,
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
    ) {
        let mut session = BulkSyncSession::new(max_cursor_limit);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);

        session.apply_snapshot(epoch, head_seq).unwrap();
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced { epoch, head_seq }
        );
    }
}
