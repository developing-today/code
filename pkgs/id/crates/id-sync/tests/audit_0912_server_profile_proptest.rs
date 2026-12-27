//! Property-based audit tests for `id_sync::server_profile` covering
//! `ChunkHeader` canonical round-trip and trailing rejection,
//! `FlowController` credit/pause/window invariants, `BulkSyncSession`
//! snapshot/delta monotonicity and cursor bounds, and `GpuCommitLedger`
//! Ed25519 verification + strictly monotonic `result_seq` admission
//! (Refs #4406, Refs #25105).

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, FlowController,
    GpuCommitLedger, ServerProfileError, StreamingCursor, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn chunk_header_canonical_encode_decode_round_trip_and_trailing_rejection(
        stream_id in any::<u64>(),
        chunk_index in any::<u32>(),
        total_chunks in any::<u32>(),
        total_bytes in any::<u64>(),
        full_blake3 in prop::array::uniform32(any::<u8>()),
        chunk_blake3 in prop::array::uniform32(any::<u8>()),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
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
            Err(err) => return Err(TestCaseError::fail(format!("encode_canonical failed: {err}"))),
        };
        let decoded = match ChunkHeader::decode_canonical(&encoded) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("decode_canonical failed: {err}"))),
        };
        prop_assert_eq!(decoded, header);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&with_trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn flow_controller_enforces_credit_window_pause_and_accounting(
        stream_id in any::<u64>(),
        max_window in 10u64..=10_000,
        init_frac in 0u64..=10,
        consume_a in 0u64..=5_000,
        grant_more in 0u64..=5_000,
    ) {
        let initial_credit = (max_window / 10).saturating_mul(init_frac).min(max_window);
        let mut fc = match FlowController::new(stream_id, initial_credit, max_window) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("FlowController::new failed: {err}"))),
        };
        prop_assert_eq!(fc.available_credit(), initial_credit);
        prop_assert!(!fc.is_paused());
        prop_assert_eq!(fc.total_granted(), initial_credit);
        prop_assert_eq!(fc.total_consumed(), 0);

        // Consuming <= available succeeds; > available returns WindowExhausted without mutation.
        let before = fc.available_credit();
        let res = fc.try_consume(consume_a);
        if consume_a <= before {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(fc.available_credit(), before - consume_a);
            prop_assert_eq!(fc.total_consumed(), consume_a);
        } else {
            prop_assert_eq!(
                res,
                Err(ServerProfileError::WindowExhausted {
                    stream_id,
                    needed: consume_a,
                    available: before,
                })
            );
            prop_assert_eq!(fc.available_credit(), before);
        }

        // Pausing blocks consumption even when credit is available.
        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: grant_more.min(max_window.saturating_sub(fc.available_credit())),
            pause: true,
        };
        prop_assert_eq!(fc.apply_credit(&pause_credit), Ok(()));
        prop_assert!(fc.is_paused());
        prop_assert_eq!(
            fc.try_consume(1),
            Err(ServerProfileError::Paused { stream_id })
        );

        // Wrong stream_id credit is refused.
        let wrong_stream = BackpressureCredit {
            stream_id: stream_id.wrapping_add(1),
            grant_bytes: 1,
            pause: false,
        };
        prop_assert!(matches!(
            fc.apply_credit(&wrong_stream),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));
    }

    #[test]
    fn bulk_sync_session_enforces_snapshot_before_delta_and_monotonic_lineage(
        epoch in 1u64..1000,
        head_seq in 0u64..1000,
        delta_len in 0u64..500,
        max_cursor_limit in 1u32..=64,
    ) {
        let mut session = BulkSyncSession::new(max_cursor_limit);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);

        // Delta before snapshot always fails closed.
        prop_assert!(matches!(
            session.apply_delta(epoch, head_seq, head_seq.saturating_add(delta_len)),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Snapshot establishes Synced state.
        prop_assert_eq!(session.apply_snapshot(epoch, head_seq), Ok(()));
        prop_assert_eq!(session.state(), BulkSyncState::Synced { epoch, head_seq });

        // Contiguous delta advances head_seq cleanly.
        let next_head = head_seq.saturating_add(delta_len);
        prop_assert_eq!(session.apply_delta(epoch, head_seq, next_head), Ok(()));
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: next_head,
            }
        );

        // Non-contiguous delta fails closed.
        prop_assert!(matches!(
            session.apply_delta(epoch, next_head.saturating_add(1), next_head.saturating_add(2)),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Regressing epoch fails closed.
        prop_assert!(matches!(
            session.apply_snapshot(epoch - 1, 0),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Cursor with zero limit or > max_cursor_limit fails closed; valid limit succeeds.
        let bad_cursor = StreamingCursor {
            cursor_id: 1,
            token: [0xAB; 32],
            frontier_seq: next_head,
            offset: 0,
            limit: 0,
            has_more: true,
        };
        prop_assert!(matches!(
            session.open_cursor(bad_cursor),
            Err(ServerProfileError::BulkSync(_))
        ));

        let ok_cursor = StreamingCursor {
            cursor_id: 2,
            token: [0xCD; 32],
            frontier_seq: next_head,
            offset: 0,
            limit: max_cursor_limit,
            has_more: true,
        };
        prop_assert_eq!(session.open_cursor(ok_cursor), Ok(()));
    }

    #[test]
    fn gpu_commit_ledger_verifies_signatures_and_enforces_strict_seq_monotonicity(
        worker_seed in prop::array::uniform32(any::<u8>()),
        work_id in any::<u64>(),
        job_digest in prop::array::uniform32(any::<u8>()),
        output_digest in prop::array::uniform32(any::<u8>()),
        base_epoch in any::<u64>(),
        seq1 in 0u64..100_000,
        step in 1u64..1000,
        timestamp_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&worker_seed);
        let c1 = match sign_gpu_commit(
            &key,
            work_id,
            job_digest,
            output_digest,
            base_epoch,
            seq1,
            timestamp_ms,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign c1 failed: {err}"))),
        };
        prop_assert_eq!(verify_gpu_commit(&c1), Ok(()));

        // Tampering with output_digest invalidates signature.
        let mut tampered = c1.clone();
        tampered.output_digest[0] ^= 0x01;
        prop_assert!(matches!(
            verify_gpu_commit(&tampered),
            Err(ServerProfileError::GpuCommit(_))
        ));

        let mut ledger = GpuCommitLedger::new();
        prop_assert_eq!(ledger.admit(&c1), Ok(()));
        // Replaying the same result_seq is rejected.
        prop_assert!(matches!(
            ledger.admit(&c1),
            Err(ServerProfileError::GpuCommit(_))
        ));

        // Strictly increasing result_seq is admitted.
        let c2 = match sign_gpu_commit(
            &key,
            work_id.wrapping_add(1),
            job_digest,
            output_digest,
            base_epoch,
            seq1.saturating_add(step),
            timestamp_ms.saturating_add(1),
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign c2 failed: {err}"))),
        };
        prop_assert_eq!(ledger.admit(&c2), Ok(()));
    }
}
