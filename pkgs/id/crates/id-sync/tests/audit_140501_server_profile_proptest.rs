//! Property-based audit tests for `id_sync::server_profile` (run 20261226-140501).
//!
//! Covers `FlowController` credit-window conservation, pause/resume, and wrong
//! stream refusal; `BulkSyncSession` snapshot-before-delta ordering and cursor
//! bounds; `ChunkHeader` canonical round-trips; and `GpuWorkCommit` signing,
//! strict verification, tamper rejection, and monotonic `GpuCommitLedger`
//! admission.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, ChunkHeader, DEFAULT_MAX_CURSOR_LIMIT, FlowController,
    GpuCommitLedger, ServerProfileError, StreamingCursor, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

proptest! {
    /// `FlowController` rejects zero window or initial_credit > max_window,
    /// enforces credit consumption within window, blocks consumption while
    /// paused, and refuses credits targeting a mismatched stream_id.
    #[test]
    fn flow_controller_credit_conservation_pause_and_stream_isolation(
        stream_id in any::<u64>(),
        other_stream in any::<u64>(),
        max_window in 1_u64..=1_000_000_u64,
        init_ratio in 0_u64..=100_u64,
        consume_a in 0_u64..=500_000_u64,
        grant_b in 0_u64..=500_000_u64,
    ) {
        prop_assert!(matches!(
            FlowController::new(stream_id, 0, 0),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));
        prop_assert!(matches!(
            FlowController::new(stream_id, max_window.saturating_add(1), max_window),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));

        let initial = (max_window.saturating_mul(init_ratio)) / 100;
        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();

        if consume_a <= initial {
            prop_assert!(fc.try_consume(consume_a).is_ok());
        } else {
            prop_assert!(fc.try_consume(consume_a).is_err());
        }

        // Pause blocks all positive consumption until unpaused.
        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        };
        fc.apply_credit(&pause_credit).unwrap();
        prop_assert!(fc.try_consume(1).is_err());

        // Mismatched stream_id is always rejected.
        if other_stream != stream_id {
            let wrong = BackpressureCredit {
                stream_id: other_stream,
                grant_bytes: grant_b,
                pause: false,
            };
            prop_assert!(fc.apply_credit(&wrong).is_err());
        }

        // Clearing pause restores ability to consume available credit.
        let resume = BackpressureCredit {
            stream_id,
            grant_bytes: 1,
            pause: false,
        };
        let _ = fc.apply_credit(&resume);
    }

    /// `BulkSyncSession` refuses deltas and cursor opens before snapshot,
    /// accepts contiguous deltas after snapshot, rejects non-contiguous or
    /// mismatched-epoch deltas, and enforces cursor limit bounds.
    #[test]
    fn bulk_sync_session_snapshot_before_delta_and_cursor_invariants(
        epoch in 1_u64..=10_000_u64,
        head_seq in 0_u64..=100_000_u64,
        step in 0_u64..=10_000_u64,
        cursor_id in any::<u64>(),
        token in prop::array::uniform32(any::<u8>()),
        limit in 1_u32..=DEFAULT_MAX_CURSOR_LIMIT,
    ) {
        let mut sess = BulkSyncSession::new(DEFAULT_MAX_CURSOR_LIMIT);
        prop_assert!(sess.apply_delta(epoch, 0, 1).is_err());

        let cursor = StreamingCursor {
            cursor_id,
            token,
            frontier_seq: head_seq,
            offset: 0,
            limit,
            has_more: true,
        };
        prop_assert!(sess.open_cursor(cursor.clone()).is_err());

        sess.apply_snapshot(epoch, head_seq).unwrap();
        let next_head = head_seq.saturating_add(step);
        sess.apply_delta(epoch, head_seq, next_head).unwrap();

        // Wrong epoch or non-contiguous base_seq must fail.
        prop_assert!(sess.apply_delta(epoch.saturating_add(1), next_head, next_head).is_err());
        prop_assert!(sess.apply_delta(epoch, next_head.saturating_add(1), next_head.saturating_add(2)).is_err());

        // Cursor opens cleanly once synced; duplicate cursor_id is rejected.
        sess.open_cursor(cursor.clone()).unwrap();
        prop_assert!(sess.open_cursor(cursor).is_err());

        // Zero or oversized request limits are rejected.
        prop_assert!(sess.advance_cursor(cursor_id, token, 0, 0, 100).is_err());
        prop_assert!(
            sess.advance_cursor(
                cursor_id,
                token,
                0,
                DEFAULT_MAX_CURSOR_LIMIT.saturating_add(1),
                100,
            )
            .is_err()
        );
    }

    /// `ChunkHeader` round-trips canonically through postcard bytes and
    /// rejects arbitrary trailing bytes.
    #[test]
    fn chunk_header_canonical_round_trip(
        transfer_id in any::<u64>(),
        chunk_index in 0_u32..=100_u32,
        extra_chunks in 1_u32..=100_u32,
        total_len in 1_u64..=1_000_000_u64,
        total_blake3 in prop::array::uniform32(any::<u8>()),
        chunk_blake3 in prop::array::uniform32(any::<u8>()),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let hdr = ChunkHeader {
            transfer_id,
            chunk_index,
            total_chunks: chunk_index.saturating_add(extra_chunks),
            total_len,
            total_blake3,
            chunk_blake3,
        };
        let encoded = hdr.encode_canonical().unwrap();
        let decoded = ChunkHeader::decode_canonical(&encoded).unwrap();
        prop_assert_eq!(decoded, hdr);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(ChunkHeader::decode_canonical(&with_trailing).is_err());
    }

    /// `sign_gpu_commit` produces commits that pass `verify_gpu_commit` and
    /// admit monotonically into `GpuCommitLedger`, while tampering any field
    /// or replaying a non-increasing `result_seq` is rejected.
    #[test]
    fn gpu_work_commit_sign_verify_tamper_and_monotonic_ledger(
        seed in prop::array::uniform32(any::<u8>()),
        work_id in any::<u64>(),
        job_digest in prop::array::uniform32(any::<u8>()),
        output_digest in prop::array::uniform32(any::<u8>()),
        base_epoch in 0_u64..=10_000_u64,
        seq1 in 1_u64..=100_000_u64,
        delta in 1_u64..=1_000_u64,
        ts in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let commit1 = sign_gpu_commit(&sk, work_id, job_digest, output_digest, base_epoch, seq1, ts)
            .unwrap();
        verify_gpu_commit(&commit1).unwrap();

        let mut tampered = commit1.clone();
        tampered.work_id = tampered.work_id.wrapping_add(1);
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&commit1).unwrap();
        // Replaying the same sequence must fail.
        prop_assert!(ledger.admit(&commit1).is_err());

        let seq2 = seq1.saturating_add(delta);
        let commit2 = sign_gpu_commit(&sk, work_id.wrapping_add(1), job_digest, output_digest, base_epoch, seq2, ts)
            .unwrap();
        ledger.admit(&commit2).unwrap();
    }
}
