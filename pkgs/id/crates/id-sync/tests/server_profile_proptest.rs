//! Property-based tests for `id_sync::server_profile`.
//!
//! Verifies `ChunkHeader` canonical postcard round-trips and trailing-byte
//! rejection, `FlowController` credit conservation and pause/window bounds,
//! `BulkSyncSession` snapshot/delta monotonicity and cursor pagination, and
//! `GpuWorkCommit` / `GpuCommitLedger` Ed25519 signing, tamper detection,
//! and strict sequence monotonicity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, FlowController,
    GpuCommitLedger, ServerProfileError, StreamingCursor, gpu_commit_signing_digest,
    sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum FlowOp {
    Grant { bytes: u64, pause: bool },
    Consume { bytes: u64 },
}

fn arb_flow_op() -> impl Strategy<Value = FlowOp> {
    prop_oneof![
        (0u64..1024, any::<bool>()).prop_map(|(bytes, pause)| FlowOp::Grant { bytes, pause }),
        (0u64..1024).prop_map(|bytes| FlowOp::Consume { bytes }),
    ]
}

proptest! {
    #[test]
    fn chunk_header_canonical_round_trip_and_trailing_rejection(
        stream_id in any::<u64>(),
        chunk_index in any::<u32>(),
        total_chunks in 1u32..=u32::MAX,
        total_bytes in 1u64..=u64::MAX,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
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
    fn flow_controller_preserves_credit_conservation_and_window_bounds(
        stream_id in any::<u64>(),
        max_window in 1u64..4096,
        initial_ratio in 0u64..=4096,
        ops in prop::collection::vec(arb_flow_op(), 1..40),
    ) {
        let initial = initial_ratio.min(max_window);
        // Zero max_window always fails closed.
        prop_assert!(matches!(
            FlowController::new(stream_id, 0, 0),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));

        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);

        // Wrong stream_id always fails closed.
        let wrong_stream = BackpressureCredit {
            stream_id: stream_id.wrapping_add(1),
            grant_bytes: 1,
            pause: false,
        };
        prop_assert!(matches!(
            fc.apply_credit(&wrong_stream),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));

        for op in ops {
            match op {
                FlowOp::Grant { bytes, pause } => {
                    let prev_avail = fc.available_credit();
                    let prev_granted = fc.total_granted();
                    let res = fc.apply_credit(&BackpressureCredit {
                        stream_id,
                        grant_bytes: bytes,
                        pause,
                    });
                    if prev_avail.checked_add(bytes).is_some_and(|n| n <= max_window)
                        && prev_granted.checked_add(bytes).is_some()
                    {
                        prop_assert!(res.is_ok());
                        prop_assert_eq!(fc.is_paused(), pause);
                    } else {
                        prop_assert!(res.is_err());
                        prop_assert_eq!(fc.available_credit(), prev_avail);
                        prop_assert_eq!(fc.total_granted(), prev_granted);
                    }
                }
                FlowOp::Consume { bytes } => {
                    let prev_avail = fc.available_credit();
                    let prev_consumed = fc.total_consumed();
                    let res = fc.try_consume(bytes);
                    if fc.is_paused() {
                        prop_assert_eq!(res, Err(ServerProfileError::Paused { stream_id }));
                    } else if bytes > prev_avail {
                        prop_assert_eq!(
                            res,
                            Err(ServerProfileError::WindowExhausted {
                                stream_id,
                                needed: bytes,
                                available: prev_avail,
                            })
                        );
                    } else {
                        prop_assert!(res.is_ok());
                        prop_assert_eq!(fc.available_credit(), prev_avail - bytes);
                        prop_assert_eq!(fc.total_consumed(), prev_consumed + bytes);
                    }
                }
            }
            // Conservation invariant and window bound hold after every step.
            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(
                fc.total_consumed().checked_add(fc.available_credit()),
                Some(fc.total_granted())
            );
        }
    }

    #[test]
    fn bulk_sync_session_enforces_snapshot_before_delta_and_cursor_pagination(
        epoch in 1u64..100,
        head_seq in 0u64..1_000,
        delta_len in 0u64..500,
        max_limit in 1u32..32,
        total_items in 1u64..128,
        page_limit in 1u32..32,
        token in any::<[u8; 32]>(),
    ) {
        let mut session = BulkSyncSession::new(max_limit);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);

        // Delta before snapshot fails closed.
        prop_assert!(session.apply_delta(epoch, 0, 1).is_err());

        session.apply_snapshot(epoch, head_seq).unwrap();
        prop_assert_eq!(session.state(), BulkSyncState::Synced { epoch, head_seq });

        // Non-contiguous delta fails closed.
        prop_assert!(session.apply_delta(epoch, head_seq.saturating_add(1), head_seq.saturating_add(2)).is_err());

        // Contiguous delta advances head_seq.
        let new_head = head_seq.saturating_add(delta_len);
        session.apply_delta(epoch, head_seq, new_head).unwrap();
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: new_head,
            }
        );

        // Cursor pagination advances monotonically until exhausted, then auto-closes.
        let eff_limit = page_limit.min(max_limit);
        session
            .open_cursor(StreamingCursor {
                cursor_id: 1,
                token,
                frontier_seq: new_head,
                offset: 0,
                limit: eff_limit,
                has_more: true,
            })
            .unwrap();

        let mut offset = 0u64;
        loop {
            let next = session
                .advance_cursor(1, token, offset, eff_limit, total_items)
                .unwrap();
            let expected_offset = offset.saturating_add(u64::from(eff_limit)).min(total_items);
            prop_assert_eq!(next.offset, expected_offset);
            prop_assert_eq!(next.has_more, expected_offset < total_items);
            offset = next.offset;
            if !next.has_more {
                // Cursor is closed once exhausted.
                prop_assert!(session.advance_cursor(1, token, offset, eff_limit, total_items).is_err());
                break;
            }
        }
    }

    #[test]
    fn gpu_work_commit_sign_verify_tamper_and_ledger_monotonicity(
        seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in any::<u64>(),
        seq1 in 0u64..(u64::MAX - 10),
        step in 1u64..10,
        timestamp_ms in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let c1 = sign_gpu_commit(&sk, work_id, job_digest, output_digest, base_epoch, seq1, timestamp_ms).unwrap();
        let d1 = gpu_commit_signing_digest(&c1).unwrap();
        let d2 = gpu_commit_signing_digest(&c1).unwrap();
        prop_assert_eq!(d1, d2);
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        // Tampering with output_digest fails closed.
        let mut tampered = c1.clone();
        tampered.output_digest[0] ^= 0xff;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        // Ledger enforces strictly increasing result_seq per (worker_pubkey, base_epoch).
        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&c1).unwrap();
        // Replay of same seq fails closed.
        prop_assert!(ledger.admit(&c1).is_err());

        let c2 = sign_gpu_commit(
            &sk,
            work_id.wrapping_add(1),
            job_digest,
            output_digest,
            base_epoch,
            seq1 + step,
            timestamp_ms.saturating_add(1),
        )
        .unwrap();
        ledger.admit(&c2).unwrap();
    }
}
