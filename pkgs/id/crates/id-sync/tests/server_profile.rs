//! Tests for `S3.19` server bulk chunking, bounded reassembly, backpressure,
//! streaming cursors, and Ed25519-signed GPU work commits (`#27689`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    EXT_CHUNK_META, NegotiationConfig, ProfileSession, SessionRole, WireProfile,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, CHUNK_METADATA_OVERHEAD_BYTES, ChunkHeader,
    ChunkReassembler, DEFAULT_MAX_CHUNKS_PER_STREAM, FlowController, GpuCommitLedger,
    MAX_CHUNK_PAYLOAD_BYTES, ReassemblerLimits, ServerProfileError, StreamingCursor, chunk_payload,
    sign_gpu_commit, verify_gpu_commit,
};
use id_sync::wire_frame::{FrameV1, MAX_FRAME_BYTES};
use proptest::prelude::*;

fn server_session() -> id_sync::profile_negotiation::NegotiatedSession {
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Server),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [9; 16]).unwrap();
    srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap().0
}

fn thin_session() -> id_sync::profile_negotiation::NegotiatedSession {
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [8; 16]).unwrap();
    srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap().0
}

/// Oracle: multi-MB (3 MiB) snapshot chunking keeps EVERY encoded `FrameV1`
/// strictly `<= 1 MiB` (`MAX_FRAME_BYTES`), handles out-of-order delivery and
/// idempotent duplicate chunks, reassembles byte-for-byte with matching BLAKE3,
/// and releases buffered memory immediately on completion.
#[test]
fn multi_mb_chunking_out_of_order_and_memory_release() {
    let session = server_session();
    let thin = thin_session();
    // Deterministic 3 MiB payload.
    let data: Vec<u8> = (0..(3 * 1024 * 1024))
        .map(|i| u8::try_from((i * 31 + 17) & 0xFF).unwrap())
        .collect();
    assert!(matches!(
        chunk_payload(&thin, [1; 32], None, 7, 1, 100, &data[..64], 64),
        Err(ServerProfileError::ProfileDisallowed(WireProfile::Thin))
    ));

    let frames = chunk_payload(
        &session,
        [1; 32],
        Some([2; 32]),
        42,
        10,
        500,
        &data,
        MAX_CHUNK_PAYLOAD_BYTES,
    )
    .unwrap();
    assert_eq!(frames.len(), 6);
    for frame in &frames {
        let encoded = frame.encode().unwrap();
        assert!(encoded.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&encoded).unwrap();
        session.validate_frame(&decoded).unwrap();
    }

    let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
    // Deliver out of order: reverse order, plus an idempotent duplicate of chunk 0.
    let mut completed = None;
    for idx in [5, 2, 0, 0, 4, 1, 3] {
        let res = reassembler.ingest_frame(&frames[idx], 1000).unwrap();
        if let Some(done) = res {
            completed = Some(done);
        }
    }
    let done = completed.expect("stream should complete");
    assert_eq!(done.stream_id, 42);
    assert_eq!(done.total_chunks, 6);
    assert_eq!(done.data, data);
    assert_eq!(done.blake3_digest, *blake3::hash(&data).as_bytes());
    assert_eq!(reassembler.active_streams(), 0);
    assert_eq!(reassembler.buffered_bytes(), 0);
}

/// Oracle: fail-closed reassembler rejects corrupt chunk BLAKE3, conflicting
/// duplicate chunk bytes, mid-stream header mutation, oversized declared stream,
/// aggregate buffer exhaustion, and timeout eviction releases memory.
#[test]
fn chunk_reassembler_fail_closed_guards() {
    let session = server_session();
    let data = vec![0x5A_u8; 4096];
    let frames = chunk_payload(&session, [1; 32], None, 11, 0, 0, &data, 1024).unwrap();
    assert_eq!(frames.len(), 4);

    // 1. Corrupt chunk payload -> DigestMismatch("chunk").
    let mut corrupt = frames[0].clone();
    corrupt.payload[0] ^= 0xFF;
    let mut r = ChunkReassembler::new(ReassemblerLimits::default());
    assert_eq!(
        r.ingest_frame(&corrupt, 10),
        Err(ServerProfileError::DigestMismatch("chunk"))
    );
    assert_eq!(r.buffered_bytes(), 0);

    // 2. Conflicting duplicate chunk bytes -> rejected and stream evicted.
    let mut r2 = ChunkReassembler::new(ReassemblerLimits::default());
    assert!(r2.ingest_frame(&frames[0], 10).unwrap().is_none());
    let mut conflict = frames[0].clone();
    conflict.payload[0] ^= 0x01;
    let hdr_bytes = conflict
        .extension(EXT_CHUNK_META)
        .unwrap()
        .unwrap()
        .to_vec();
    let mut hdr = ChunkHeader::decode_canonical(&hdr_bytes).unwrap();
    hdr.chunk_blake3 = *blake3::hash(&conflict.payload).as_bytes();
    conflict.extensions.retain(|(k, _)| *k != EXT_CHUNK_META);
    conflict
        .extensions
        .push((EXT_CHUNK_META, hdr.encode_canonical().unwrap()));
    assert!(matches!(
        r2.ingest_frame(&conflict, 11),
        Err(ServerProfileError::ReassemblyRejected(_))
    ));
    assert_eq!(r2.buffered_bytes(), 0);

    // 3. Inconsistent total_bytes mid-stream -> rejected and stream evicted.
    let mut r3 = ChunkReassembler::new(ReassemblerLimits::default());
    assert!(r3.ingest_frame(&frames[0], 10).unwrap().is_none());
    let mut mutated = frames[1].clone();
    let hdr_bytes = mutated.extension(EXT_CHUNK_META).unwrap().unwrap().to_vec();
    let mut hdr = ChunkHeader::decode_canonical(&hdr_bytes).unwrap();
    hdr.total_bytes += 1;
    mutated.extensions.retain(|(k, _)| *k != EXT_CHUNK_META);
    mutated
        .extensions
        .push((EXT_CHUNK_META, hdr.encode_canonical().unwrap()));
    assert!(matches!(
        r3.ingest_frame(&mutated, 12),
        Err(ServerProfileError::ReassemblyRejected(_))
    ));
    assert_eq!(r3.buffered_bytes(), 0);

    // 4. Oversized single stream and aggregate memory cap.
    let mut tight = ChunkReassembler::new(ReassemblerLimits {
        max_concurrent_streams: 1,
        max_single_stream_bytes: 2048,
        max_chunks_per_stream: DEFAULT_MAX_CHUNKS_PER_STREAM,
        max_total_buffered_bytes: 1500,
        stream_timeout_ms: 100,
    });
    assert!(matches!(
        tight.ingest_frame(&frames[0], 0),
        Err(ServerProfileError::ReassemblyRejected(_))
    ));

    // 5. Idle stream timeout eviction frees buffer (including per-chunk overhead).
    let mut exp = ChunkReassembler::new(ReassemblerLimits {
        stream_timeout_ms: 50,
        ..ReassemblerLimits::default()
    });
    assert!(exp.ingest_frame(&frames[0], 100).unwrap().is_none());
    assert_eq!(exp.buffered_bytes(), 1024 + CHUNK_METADATA_OVERHEAD_BYTES);
    assert_eq!(exp.evict_expired(149), 0);
    assert_eq!(exp.evict_expired(150), 1);
    assert_eq!(exp.buffered_bytes(), 0);
    assert_eq!(exp.active_streams(), 0);

    // 6. Full-stream BLAKE3 mismatch rejected and buffer freed.
    let mut bad_full_frames = frames.clone();
    for f in &mut bad_full_frames {
        let hb = f.extension(EXT_CHUNK_META).unwrap().unwrap().to_vec();
        let mut h = ChunkHeader::decode_canonical(&hb).unwrap();
        h.full_blake3[0] ^= 0xFF;
        f.extensions.retain(|(k, _)| *k != EXT_CHUNK_META);
        f.extensions
            .push((EXT_CHUNK_META, h.encode_canonical().unwrap()));
    }
    let mut rf = ChunkReassembler::new(ReassemblerLimits::default());
    for f in &bad_full_frames[..3] {
        assert!(rf.ingest_frame(f, 0).unwrap().is_none());
    }
    assert_eq!(
        rf.ingest_frame(&bad_full_frames[3], 1),
        Err(ServerProfileError::DigestMismatch("full_stream"))
    );
    assert_eq!(rf.buffered_bytes(), 0);
}

/// Oracle: `BulkSyncSession` MBT — delta and cursor rejected before snapshot;
/// snapshot commits epoch/head; contiguous delta advances head; streaming
/// cursor enforces token, monotonic offset, bounded limit, and auto-closes at end.
#[test]
fn bulk_sync_session_and_cursor_mbt() {
    let mut bulk = BulkSyncSession::new(4);
    assert_eq!(bulk.state(), BulkSyncState::AwaitingSnapshot);
    assert!(bulk.apply_delta(1, 0, 1).is_err());

    let token = [0x33_u8; 32];
    let cursor = StreamingCursor {
        cursor_id: 7,
        token,
        frontier_seq: 100,
        offset: 0,
        limit: 4,
        has_more: true,
    };
    assert!(bulk.open_cursor(cursor.clone()).is_err());

    bulk.apply_snapshot(1, 100).unwrap();
    assert!(bulk.apply_delta(2, 100, 101).is_err()); // wrong epoch
    assert!(bulk.apply_delta(1, 99, 101).is_err()); // non-contiguous
    bulk.apply_delta(1, 100, 105).unwrap();
    assert_eq!(
        bulk.state(),
        BulkSyncState::Synced {
            epoch: 1,
            head_seq: 105
        }
    );

    // Over-limit cursor refused.
    let mut too_big = cursor.clone();
    too_big.limit = 5;
    assert!(bulk.open_cursor(too_big).is_err());

    bulk.open_cursor(cursor).unwrap();
    // Bad token / non-monotonic offset rejected.
    assert!(bulk.advance_cursor(7, [0x99; 32], 0, 4, 10).is_err());
    assert!(bulk.advance_cursor(7, token, 1, 4, 10).is_err());
    assert!(bulk.advance_cursor(7, token, 0, 0, 10).is_err());

    let p1 = bulk.advance_cursor(7, token, 0, 4, 10).unwrap();
    assert_eq!(p1.offset, 4);
    assert!(p1.has_more);
    let p2 = bulk.advance_cursor(7, token, 4, 4, 10).unwrap();
    assert_eq!(p2.offset, 8);
    assert!(p2.has_more);
    let p3 = bulk.advance_cursor(7, token, 8, 4, 10).unwrap();
    assert_eq!(p3.offset, 10);
    assert!(!p3.has_more);
    // Exhausted cursor is retired.
    assert!(bulk.advance_cursor(7, token, 10, 4, 10).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Oracle: chunking roundtrip identity for arbitrary payload lengths and
    /// chunk sizes, with every chunk frame strictly within `MAX_FRAME_BYTES`.
    #[test]
    fn pbt_chunk_roundtrip(
        data in proptest::collection::vec(any::<u8>(), 1..16_384),
        max_chunk in 128_usize..4096,
        stream_id in any::<u64>(),
    ) {
        let session = server_session();
        let frames = chunk_payload(&session, [1; 32], None, stream_id, 0, 1, &data, max_chunk).unwrap();
        let mut r = ChunkReassembler::new(ReassemblerLimits::default());
        let mut out = None;
        for f in frames.iter().rev() {
            prop_assert!(f.encode().unwrap().len() <= MAX_FRAME_BYTES);
            if let Some(done) = r.ingest_frame(f, 0).unwrap() {
                out = Some(done);
            }
        }
        let done = out.unwrap();
        prop_assert_eq!(done.data, data);
        prop_assert_eq!(r.buffered_bytes(), 0);
    }

    /// Oracle: backpressure credit conservation — `available_credit == total_granted - total_consumed`,
    /// never exceeding `max_window_bytes`, and paused streams refuse sends.
    #[test]
    fn pbt_backpressure_credit_conservation(
        ops in proptest::collection::vec((any::<bool>(), 0_u64..1024, any::<bool>()), 0..64),
    ) {
        let max_win = 4096_u64;
        let mut fc = FlowController::new(9, 1024, max_win).unwrap();
        for (is_grant, amount, pause) in ops {
            if is_grant {
                let before_credit = fc.available_credit();
                let before_granted = fc.total_granted();
                let before_paused = fc.is_paused();
                let res = fc.apply_credit(&BackpressureCredit {
                    stream_id: 9,
                    grant_bytes: amount,
                    pause,
                });
                if before_credit.checked_add(amount).is_some_and(|n| n <= max_win)
                    && before_granted.checked_add(amount).is_some()
                {
                    prop_assert!(res.is_ok());
                    prop_assert_eq!(fc.available_credit(), before_credit + amount);
                    prop_assert_eq!(fc.total_granted(), before_granted + amount);
                    prop_assert_eq!(fc.is_paused(), pause);
                } else {
                    prop_assert!(res.is_err());
                    prop_assert_eq!(fc.available_credit(), before_credit);
                    prop_assert_eq!(fc.total_granted(), before_granted);
                    prop_assert_eq!(fc.is_paused(), before_paused);
                }
            } else {
                let before = fc.available_credit();
                let res = fc.try_consume(amount);
                if fc.is_paused() || amount > before {
                    prop_assert!(res.is_err());
                    prop_assert_eq!(fc.available_credit(), before);
                } else {
                    prop_assert!(res.is_ok());
                    prop_assert_eq!(fc.available_credit(), before - amount);
                }
            }
            prop_assert!(fc.available_credit() <= max_win);
            prop_assert_eq!(fc.available_credit(), fc.total_granted() - fc.total_consumed());
        }
    }

    /// Oracle: Ed25519 strict signature verification — valid signed GPU commits
    /// verify and advance monotonic ledger; tampering any field, pubkey, or
    /// signature byte causes immediate rejection.
    #[test]
    fn pbt_gpu_commit_sign_verify_and_tamper_reject(
        seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in any::<u64>(),
        result_seq in 1_u64..1000,
        timestamp_ms in any::<u64>(),
        flip_idx in 0_usize..64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let commit = sign_gpu_commit(&key, work_id, job_digest, output_digest, base_epoch, result_seq, timestamp_ms).unwrap();
        prop_assert!(verify_gpu_commit(&commit).is_ok());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&commit).is_ok());
        // Replay with same result_seq rejected.
        prop_assert!(ledger.admit(&commit).is_err());

        // Tamper signature.
        let mut bad_sig = commit.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert!(verify_gpu_commit(&bad_sig).is_err());

        // Tamper output_digest.
        let mut bad_out = commit.clone();
        bad_out.output_digest[flip_idx % 32] ^= 0x01;
        prop_assert!(verify_gpu_commit(&bad_out).is_err());

        // Tamper work_id.
        let mut bad_id = commit;
        bad_id.work_id = bad_id.work_id.wrapping_add(1);
        prop_assert!(verify_gpu_commit(&bad_id).is_err());
    }
}

/// Oracle: SRV-CHUNK-1/2/3, SRV-FLOW-1, and SRV-BULK-1/2 regression guards.
#[test]
fn server_profile_r2_regression_guards() {
    let session = server_session();
    let payload = vec![0x7C_u8; 2048];
    let frames = chunk_payload(&session, [0x02; 32], None, 77, 0, 0, &payload, 1024).unwrap();
    assert_eq!(frames.len(), 2);

    // SRV-CHUNK-1: spoofed sender [0xEE; 32] with same stream_id=77 cannot abort [0x02; 32]'s stream.
    let mut r = ChunkReassembler::new(ReassemblerLimits::default());
    assert!(r.ingest_frame(&frames[0], 10).unwrap().is_none());
    let mut attacker = frames[1].clone();
    attacker.sender = [0xEE; 32];
    let hdr_b = attacker
        .extension(EXT_CHUNK_META)
        .unwrap()
        .unwrap()
        .to_vec();
    let mut hdr = ChunkHeader::decode_canonical(&hdr_b).unwrap();
    hdr.total_bytes += 1;
    attacker.extensions.retain(|(k, _)| *k != EXT_CHUNK_META);
    attacker
        .extensions
        .push((EXT_CHUNK_META, hdr.encode_canonical().unwrap()));
    // Attacker starts its own stream key ([0xEE; 32], 77), leaving ([0x02; 32], 77) intact.
    assert!(r.ingest_frame(&attacker, 11).unwrap().is_none());
    let done = r
        .ingest_frame(&frames[1], 12)
        .unwrap()
        .expect("legitimate sender stream must still complete");
    assert_eq!(done.data, payload);

    // SRV-CHUNK-2: 1,000 x 1-byte chunks charge 129,000 B (not 1,000 B), and
    // total_chunks = 16_777_216 is rejected upfront.
    let tiny_data = vec![0x42_u8; 1_000];
    let tiny_full = *blake3::hash(&tiny_data).as_bytes();
    let one_byte = [0x42_u8];
    let one_digest = *blake3::hash(&one_byte).as_bytes();
    let mut r_amp = ChunkReassembler::new(ReassemblerLimits::default());
    for idx in 0..1_000_u32 {
        let mut f = frames[0].clone();
        f.payload = one_byte.to_vec();
        let h = ChunkHeader {
            stream_id: 500,
            chunk_index: idx,
            total_chunks: 1_000,
            total_bytes: 1_000,
            full_blake3: tiny_full,
            chunk_blake3: one_digest,
        };
        f.stream_id = 500;
        f.extensions.retain(|(k, _)| *k != EXT_CHUNK_META);
        f.extensions
            .push((EXT_CHUNK_META, h.encode_canonical().unwrap()));
        if idx < 999 {
            assert!(r_amp.ingest_frame(&f, 0).unwrap().is_none());
        } else {
            assert_eq!(
                r_amp.buffered_bytes(),
                999 * (1 + CHUNK_METADATA_OVERHEAD_BYTES)
            );
            assert!(r_amp.ingest_frame(&f, 0).unwrap().is_some());
        }
    }
    assert_eq!(r_amp.buffered_bytes(), 0);

    let mut huge_chunks = frames[0].clone();
    huge_chunks.payload = vec![0x01];
    huge_chunks.stream_id = 900;
    let huge_hdr = ChunkHeader {
        stream_id: 900,
        chunk_index: 0,
        total_chunks: 16_777_216,
        total_bytes: 16_777_216,
        full_blake3: [0; 32],
        chunk_blake3: *blake3::hash(&[0x01]).as_bytes(),
    };
    huge_chunks.extensions.retain(|(k, _)| *k != EXT_CHUNK_META);
    huge_chunks
        .extensions
        .push((EXT_CHUNK_META, huge_hdr.encode_canonical().unwrap()));
    assert!(matches!(
        r_amp.ingest_frame(&huge_chunks, 0),
        Err(ServerProfileError::ReassemblyRejected(_))
    ));

    // SRV-CHUNK-2b: total_chunks > total_bytes rejected upfront.
    let mut impossible = frames[0].clone();
    impossible.payload = vec![0x01];
    impossible.stream_id = 901;
    let imp_hdr = ChunkHeader {
        stream_id: 901,
        chunk_index: 0,
        total_chunks: 10,
        total_bytes: 5,
        full_blake3: [0; 32],
        chunk_blake3: *blake3::hash(&[0x01]).as_bytes(),
    };
    impossible.extensions.retain(|(k, _)| *k != EXT_CHUNK_META);
    impossible
        .extensions
        .push((EXT_CHUNK_META, imp_hdr.encode_canonical().unwrap()));
    assert!(matches!(
        r_amp.ingest_frame(&impossible, 0),
        Err(ServerProfileError::ReassemblyRejected(_))
    ));

    // SRV-CHUNK-3: frame.major != SCHEMA_MAJOR rejected inside ingest_frame.
    let mut bad_major = frames[0].clone();
    bad_major.major = 2;
    assert!(matches!(
        r_amp.ingest_frame(&bad_major, 0),
        Err(ServerProfileError::Frame(
            id_sync::wire_frame::FrameError::UnsupportedMajor(2)
        ))
    ));

    // SRV-BULK-1: epoch advance invalidates open cursors from prior epochs.
    let mut bulk = BulkSyncSession::new(4);
    bulk.apply_snapshot(1, 50).unwrap();
    let tok = [0xAA; 32];
    bulk.open_cursor(StreamingCursor {
        cursor_id: 1,
        token: tok,
        frontier_seq: 50,
        offset: 0,
        limit: 4,
        has_more: true,
    })
    .unwrap();
    bulk.apply_snapshot(2, 0).unwrap();
    assert!(bulk.advance_cursor(1, tok, 0, 4, 10).is_err());

    // SRV-BULK-2: offset > total_items or offset < cursor.offset rejected without clamping.
    bulk.open_cursor(StreamingCursor {
        cursor_id: 2,
        token: tok,
        frontier_seq: 0,
        offset: 0,
        limit: 4,
        has_more: true,
    })
    .unwrap();
    let p1 = bulk.advance_cursor(2, tok, 0, 4, 10).unwrap();
    assert_eq!(p1.offset, 4);
    assert!(bulk.advance_cursor(2, tok, 2, 4, 10).is_err());
    assert!(bulk.advance_cursor(2, tok, 4, 4, 2).is_err());
    assert!(bulk.advance_cursor(2, tok, 11, 4, 10).is_err());

    // SRV-FLOW-1: total_granted overflow rejected without breaking conservation invariant.
    let mut fc = FlowController::new(1, u64::MAX, u64::MAX).unwrap();
    fc.try_consume(u64::MAX).unwrap();
    assert_eq!(fc.available_credit(), 0);
    assert_eq!(fc.total_granted(), u64::MAX);
    assert_eq!(fc.total_consumed(), u64::MAX);
    assert!(matches!(
        fc.apply_credit(&BackpressureCredit {
            stream_id: 1,
            grant_bytes: 1,
            pause: true,
        }),
        Err(ServerProfileError::InvalidBackpressure(_))
    ));
    assert_eq!(fc.available_credit(), 0);
    assert_eq!(fc.total_granted(), u64::MAX);
    assert!(!fc.is_paused());
}
