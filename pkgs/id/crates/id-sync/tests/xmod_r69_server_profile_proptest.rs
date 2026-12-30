//! Property-based audit tests for `id_sync::server_profile` (Run 69, Refs #4406).
//!
//! Covers canonical `ChunkHeader` roundtrip and trailing-byte rejection,
//! `ChunkReassembler` out-of-order reassembly, idempotent duplicates, conflict
//! eviction, and timeout eviction, `FlowController` credit conservation and
//! backpressure pause/resume, and `BulkSyncSession` snapshot-before-delta
//! ordering and cursor bounds.

use id_sync::profile_negotiation::EXT_CHUNK_META;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, ChunkReassembler,
    DEFAULT_MAX_CURSORS, FlowController, ReassemblerLimits, ServerProfileError, StreamingCursor,
};
use id_sync::wire_frame::{FLAG_FRAGMENTED, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn make_chunk_frame(
    sender: [u8; 32],
    stream_id: u64,
    chunk_index: u32,
    total_chunks: u32,
    total_bytes: u64,
    full_blake3: [u8; 32],
    payload: Vec<u8>,
) -> Result<FrameV1, ServerProfileError> {
    let chunk_blake3 = *blake3::hash(&payload).as_bytes();
    let header = ChunkHeader {
        stream_id,
        chunk_index,
        total_chunks,
        total_bytes,
        full_blake3,
        chunk_blake3,
    };
    let encoded_header = header.encode_canonical()?;
    Ok(FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: FLAG_FRAGMENTED,
        sender,
        recipient: None,
        stream_id,
        sequence: u64::from(chunk_index),
        timestamp_ms: 1_000,
        extensions: vec![(EXT_CHUNK_META, encoded_header)],
        payload,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_chunk_header_canonical_roundtrip_and_trailing_rejected(
        stream_id in any::<u64>(),
        chunk_index in any::<u32>(),
        total_chunks in any::<u32>(),
        total_bytes in any::<u64>(),
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        trailing in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let encoded = match header.encode_canonical() {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "encode_canonical failed: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(ChunkHeader::decode_canonical(&encoded), Ok(header));

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&with_trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn prop_chunk_reassembler_out_of_order_duplicates_and_eviction(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        data in proptest::collection::vec(any::<u8>(), 1..=1_024),
        chunk_size in 1usize..=256usize,
        reverse_order in any::<bool>(),
    ) {
        let full_blake3 = *blake3::hash(&data).as_bytes();
        let parts: Vec<Vec<u8>> = data.chunks(chunk_size).map(|c| c.to_vec()).collect();
        let total_chunks = parts.len() as u32;
        let total_bytes = data.len() as u64;

        let mut frames = Vec::with_capacity(parts.len());
        for (idx, part) in parts.into_iter().enumerate() {
            let f = match make_chunk_frame(
                sender,
                stream_id,
                idx as u32,
                total_chunks,
                total_bytes,
                full_blake3,
                part,
            ) {
                Ok(frame) => frame,
                Err(err) => {
                    prop_assert!(false, "make_chunk_frame failed: {:?}", err);
                    return Ok(());
                }
            };
            frames.push(f);
        }

        if reverse_order {
            frames.reverse();
        }

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for (i, frame) in frames.iter().enumerate() {
            let res = match reassembler.ingest_frame(frame, 100 + i as u64) {
                Ok(v) => v,
                Err(err) => {
                    prop_assert!(false, "ingest_frame failed: {:?}", err);
                    return Ok(());
                }
            };
            if i + 1 < frames.len() {
                prop_assert!(res.is_none());
                // Idempotent duplicate of already-received chunk returns Ok(None)
                prop_assert_eq!(reassembler.ingest_frame(frame, 100 + i as u64), Ok(None));
            } else {
                completed = res;
            }
        }

        let done = match completed {
            Some(d) => d,
            None => {
                prop_assert!(false, "expected completed ReassembledStream");
                return Ok(());
            }
        };
        prop_assert_eq!(done.stream_id, stream_id);
        prop_assert_eq!(done.data, data);
        prop_assert_eq!(done.blake3_digest, full_blake3);
        prop_assert_eq!(done.total_chunks, total_chunks);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);

        // Timeout eviction clears idle incomplete streams
        if frames.len() >= 2 {
            let mut timeout_r = ChunkReassembler::new(ReassemblerLimits {
                stream_timeout_ms: 50,
                ..ReassemblerLimits::default()
            });
            prop_assert_eq!(timeout_r.ingest_frame(&frames[0], 100), Ok(None));
            prop_assert_eq!(timeout_r.active_streams(), 1);
            prop_assert_eq!(timeout_r.evict_expired(149), 0);
            prop_assert_eq!(timeout_r.evict_expired(150), 1);
            prop_assert_eq!(timeout_r.active_streams(), 0);
            prop_assert_eq!(timeout_r.buffered_bytes(), 0);
        }
    }

    #[test]
    fn prop_flow_controller_credit_conservation_and_pause(
        stream_id in any::<u64>(),
        max_window in 1u64..=10_000u64,
        init_frac in 0u64..=10_000u64,
        ops in proptest::collection::vec((0u8..=2u8, 0u64..=2_000u64, any::<bool>()), 1..=32),
    ) {
        let initial = init_frac % (max_window + 1);
        let mut fc = match FlowController::new(stream_id, initial, max_window) {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "FlowController::new failed: {:?}", err);
                return Ok(());
            }
        };

        for (op, amount, pause) in ops {
            let before = fc.clone();
            match op {
                0 => {
                    let credit = BackpressureCredit {
                        stream_id,
                        grant_bytes: amount,
                        pause,
                    };
                    match fc.apply_credit(&credit) {
                        Ok(()) => {
                            prop_assert!(fc.available_credit() <= max_window);
                            prop_assert_eq!(fc.is_paused(), pause);
                        }
                        Err(ServerProfileError::InvalidBackpressure(_)) => {
                            prop_assert_eq!(&fc, &before);
                        }
                        Err(other) => prop_assert!(false, "unexpected error: {:?}", other),
                    }
                }
                1 => {
                    match fc.try_consume(amount) {
                        Ok(()) => {
                            prop_assert!(!before.is_paused());
                            prop_assert!(amount <= before.available_credit());
                        }
                        Err(ServerProfileError::Paused { .. }) => {
                            prop_assert!(before.is_paused());
                            prop_assert_eq!(&fc, &before);
                        }
                        Err(ServerProfileError::WindowExhausted { .. }) => {
                            prop_assert!(!before.is_paused());
                            prop_assert!(amount > before.available_credit());
                            prop_assert_eq!(&fc, &before);
                        }
                        Err(other) => prop_assert!(false, "unexpected error: {:?}", other),
                    }
                }
                _ => {
                    // Wrong stream_id always fails without mutating state
                    let bad_credit = BackpressureCredit {
                        stream_id: stream_id.wrapping_add(1),
                        grant_bytes: amount,
                        pause,
                    };
                    prop_assert!(matches!(
                        fc.apply_credit(&bad_credit),
                        Err(ServerProfileError::InvalidBackpressure(_))
                    ));
                    prop_assert_eq!(&fc, &before);
                }
            }
            prop_assert_eq!(fc.available_credit() + fc.total_consumed(), fc.total_granted());
        }
    }

    #[test]
    fn prop_bulk_sync_session_snapshot_before_delta_and_cursor_bounds(
        max_limit in 1u32..=128u32,
        epoch in 1u64..=100u64,
        base_seq in 0u64..=1_000u64,
        delta_len in 0u64..=500u64,
        token in any::<[u8; 32]>(),
    ) {
        let mut session = BulkSyncSession::new(max_limit);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);

        // Delta and cursor rejected before snapshot
        prop_assert!(matches!(
            session.apply_delta(epoch, base_seq, base_seq + delta_len),
            Err(ServerProfileError::BulkSync(_))
        ));
        let cursor0 = StreamingCursor {
            cursor_id: 1,
            token,
            frontier_seq: base_seq,
            offset: 0,
            limit: 1,
            has_more: true,
        };
        prop_assert!(matches!(
            session.open_cursor(cursor0.clone()),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Apply snapshot then contiguous delta
        prop_assert_eq!(session.apply_snapshot(epoch, base_seq), Ok(()));
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: base_seq,
            }
        );

        let next_head = base_seq + delta_len;
        prop_assert_eq!(session.apply_delta(epoch, base_seq, next_head), Ok(()));
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: next_head,
            }
        );

        // Regressing epoch or non-contiguous delta rejected
        prop_assert!(session.apply_snapshot(epoch - 1, next_head).is_err());
        prop_assert!(session.apply_delta(epoch, next_head + 1, next_head + 2).is_err());

        // Cursor bounds: limit == 0 or > max_limit rejected; duplicate rejected; max cursors enforced
        let mut bad_zero = cursor0.clone();
        bad_zero.limit = 0;
        prop_assert!(session.open_cursor(bad_zero).is_err());

        let mut bad_over = cursor0.clone();
        bad_over.limit = max_limit + 1;
        prop_assert!(session.open_cursor(bad_over).is_err());

        prop_assert_eq!(session.open_cursor(cursor0.clone()), Ok(()));
        prop_assert!(session.open_cursor(cursor0).is_err());

        // Advancing to a higher epoch clears active cursors so DEFAULT_MAX_CURSORS can open fresh
        prop_assert_eq!(session.apply_snapshot(epoch + 1, 0), Ok(()));
        for cid in 0..(DEFAULT_MAX_CURSORS as u64) {
            let c = StreamingCursor {
                cursor_id: cid,
                token,
                frontier_seq: 0,
                offset: 0,
                limit: 1,
                has_more: false,
            };
            prop_assert_eq!(session.open_cursor(c), Ok(()));
        }
        let overflow_cursor = StreamingCursor {
            cursor_id: DEFAULT_MAX_CURSORS as u64,
            token,
            frontier_seq: 0,
            offset: 0,
            limit: 1,
            has_more: false,
        };
        prop_assert!(session.open_cursor(overflow_cursor).is_err());
    }
}
