//! Property-based tests for `id_sync::server_profile`.
//!
//! Covers canonical `ChunkHeader` round-trips, `FlowController` credit
//! conservation and pause/resume enforcement, `BulkSyncSession`
//! snapshot-before-delta and monotonic epoch lineage, and `GpuWorkCommit`
//! Ed25519 signing/verification with `GpuCommitLedger` replay protection.
//!
//! Refs #4406, #27689.

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, FlowController,
    GpuCommitLedger, ServerProfileError, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ChunkHeader` round-trips identically through canonical encoding and
    /// rejects any trailing byte.
    #[test]
    fn prop_chunk_header_canonical_roundtrip(
        stream_id in any::<u64>(),
        chunk_index in 0u32..=100,
        extra_chunks in 1u32..=100,
        total_bytes in 1u64..=10_000_000,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        extra_byte in any::<u8>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks: chunk_index.saturating_add(extra_chunks),
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let Ok(bytes) = header.encode_canonical() else {
            prop_assert!(false, "ChunkHeader::encode_canonical failed");
            return Ok(());
        };
        let Ok(decoded) = ChunkHeader::decode_canonical(&bytes) else {
            prop_assert!(false, "ChunkHeader::decode_canonical failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, header);

        let mut with_trailing = bytes;
        with_trailing.push(extra_byte);
        prop_assert!(ChunkHeader::decode_canonical(&with_trailing).is_err());
    }

    /// `FlowController` conserves `available_credit + total_consumed == total_granted`,
    /// respects `pause`, and rejects over-credit consumption.
    #[test]
    fn prop_flow_controller_credit_conservation_and_pause_semantics(
        stream_id in any::<u64>(),
        max_window in 64u64..=8_192,
        initial_frac in 0u64..=64,
        consume_a in 1u64..=64,
        grant_more in 1u64..=256,
    ) {
        let initial = initial_frac.min(max_window);
        let Ok(mut fc) = FlowController::new(stream_id, initial, max_window) else {
            prop_assert!(false, "FlowController::new failed on valid window");
            return Ok(());
        };
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        if consume_a <= initial {
            prop_assert!(fc.try_consume(consume_a).is_ok());
            prop_assert_eq!(fc.total_consumed(), consume_a);
            prop_assert_eq!(
                fc.available_credit().saturating_add(fc.total_consumed()),
                fc.total_granted()
            );
        } else {
            prop_assert!(fc.try_consume(consume_a).is_err());
            prop_assert_eq!(fc.total_consumed(), 0);
        }

        // Pausing blocks consumption even when credit is available.
        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        };
        prop_assert!(fc.apply_credit(&pause_credit).is_ok());
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());

        // Unpausing and granting stays within max_window_bytes.
        let headroom = max_window.saturating_sub(fc.available_credit());
        let safe_grant = grant_more.min(headroom);
        let resume_credit = BackpressureCredit {
            stream_id,
            grant_bytes: safe_grant,
            pause: false,
        };
        prop_assert!(fc.apply_credit(&resume_credit).is_ok());
        prop_assert!(!fc.is_paused());
        prop_assert!(fc.available_credit() <= max_window);
        prop_assert_eq!(
            fc.available_credit().saturating_add(fc.total_consumed()),
            fc.total_granted()
        );
    }

    /// `BulkSyncSession` enforces snapshot-before-delta, contiguous delta
    /// sequences, and non-regressing epoch/sequence snapshots.
    #[test]
    fn prop_bulk_sync_session_snapshot_before_delta_and_monotonic_epochs(
        epoch in 1u64..=100,
        snap_seq in 0u64..=1_000,
        delta_len in 1u64..=500,
    ) {
        let mut session = BulkSyncSession::new(64);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);

        // Delta before snapshot must fail.
        prop_assert!(matches!(
            session.apply_delta(epoch, 0, 1),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Initial snapshot succeeds and transitions to Synced.
        prop_assert!(session.apply_snapshot(epoch, snap_seq).is_ok());
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: snap_seq,
            }
        );

        // Contiguous delta advances head_seq.
        let next_head = snap_seq.saturating_add(delta_len);
        prop_assert!(session.apply_delta(epoch, snap_seq, next_head).is_ok());
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: next_head,
            }
        );

        // Non-contiguous delta (wrong base_seq or wrong epoch) is rejected.
        prop_assert!(session.apply_delta(epoch, next_head.saturating_add(1), next_head.saturating_add(2)).is_err());
        prop_assert!(session.apply_delta(epoch + 1, next_head, next_head + 1).is_err());

        // Regressive snapshot in same epoch is rejected; advancing epoch succeeds.
        if next_head > 0 {
            prop_assert!(session.apply_snapshot(epoch, next_head - 1).is_err());
        }
        prop_assert!(session.apply_snapshot(epoch + 1, 0).is_ok());
    }

    /// `GpuWorkCommit` signatures verify strictly, reject output-digest tampering,
    /// and `GpuCommitLedger` enforces strictly increasing `result_seq` per worker/epoch.
    #[test]
    fn prop_gpu_work_commit_sign_verify_and_ledger_monotonicity(
        seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in 0u64..=100,
        seq1 in 1u64..=10_000,
        delta in 1u64..=1_000,
        ts in any::<u64>(),
        flip_idx in 0usize..32,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(c1) = sign_gpu_commit(&key, work_id, job_digest, output_digest, base_epoch, seq1, ts) else {
            prop_assert!(false, "sign_gpu_commit c1 failed");
            return Ok(());
        };
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        // Tampering output_digest invalidates signature.
        let mut tampered = c1.clone();
        tampered.output_digest[flip_idx] ^= 0x01;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        // Replay of same seq1 is refused.
        prop_assert!(ledger.admit(&c1).is_err());

        // Strictly higher result_seq is admitted.
        let seq2 = seq1.saturating_add(delta);
        let Ok(c2) = sign_gpu_commit(&key, work_id.wrapping_add(1), job_digest, output_digest, base_epoch, seq2, ts) else {
            prop_assert!(false, "sign_gpu_commit c2 failed");
            return Ok(());
        };
        prop_assert!(ledger.admit(&c2).is_ok());
    }
}
