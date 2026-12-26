#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::server_profile` (Run 75, seed `f15c864a9f6ebde6`).

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, DEFAULT_MAX_CURSORS,
    FlowController, GpuCommitLedger, GpuWorkCommit, ServerProfileError, StreamingCursor,
    gpu_commit_signing_digest, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn arb_chunk_header() -> impl Strategy<Value = ChunkHeader> {
    (
        any::<u64>(),
        any::<u32>(),
        any::<u32>(),
        any::<u64>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
    )
        .prop_map(
            |(stream_id, chunk_index, total_chunks, total_bytes, full_blake3, chunk_blake3)| {
                ChunkHeader {
                    stream_id,
                    chunk_index,
                    total_chunks,
                    total_bytes,
                    full_blake3,
                    chunk_blake3,
                }
            },
        )
}

#[derive(Debug, Clone)]
enum FlowOp {
    Grant {
        stream_id: u64,
        bytes: u64,
        pause: bool,
    },
    Consume(u64),
}

fn arb_flow_op(stream_id: u64) -> impl Strategy<Value = FlowOp> {
    prop_oneof![
        (
            prop_oneof![Just(stream_id), any::<u64>()],
            0u64..2048u64,
            any::<bool>()
        )
            .prop_map(|(sid, bytes, pause)| FlowOp::Grant {
                stream_id: sid,
                bytes,
                pause,
            }),
        (0u64..2048u64).prop_map(FlowOp::Consume),
    ]
}

proptest! {
    #[test]
    fn chunk_header_canonical_round_trip_and_trailing_byte_rejection(
        header in arb_chunk_header(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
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
    fn flow_controller_conserves_credits_and_rejects_invalid_updates(
        stream_id in any::<u64>(),
        max_window in 1u64..=4096u64,
        init_frac in 0u64..=4096u64,
        ops in prop::collection::vec(arb_flow_op(7), 0..=40),
    ) {
        let initial = init_frac.min(max_window);
        prop_assert!(FlowController::new(stream_id, 0, 0).is_err());
        if max_window < u64::MAX {
            prop_assert!(FlowController::new(stream_id, max_window + 1, max_window).is_err());
        }

        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();
        let mut model_avail = initial;
        let mut model_granted = initial;
        let mut model_consumed = 0u64;
        let mut model_paused = false;

        for op in ops {
            match op {
                FlowOp::Grant { stream_id: sid, bytes, pause } => {
                    let target_sid = if sid == 7 { stream_id } else { sid };
                    let credit = BackpressureCredit {
                        stream_id: target_sid,
                        grant_bytes: bytes,
                        pause,
                    };
                    let res = fc.apply_credit(&credit);
                    let valid = target_sid == stream_id
                        && model_avail.checked_add(bytes).is_some_and(|n| n <= max_window)
                        && model_granted.checked_add(bytes).is_some();
                    if valid {
                        prop_assert!(res.is_ok());
                        model_avail += bytes;
                        model_granted += bytes;
                        model_paused = pause;
                    } else {
                        prop_assert!(matches!(res, Err(ServerProfileError::InvalidBackpressure(_))));
                    }
                }
                FlowOp::Consume(bytes) => {
                    let res = fc.try_consume(bytes);
                    if model_paused {
                        prop_assert_eq!(res, Err(ServerProfileError::Paused { stream_id }));
                    } else if bytes > model_avail {
                        prop_assert_eq!(
                            res,
                            Err(ServerProfileError::WindowExhausted {
                                stream_id,
                                needed: bytes,
                                available: model_avail,
                            })
                        );
                    } else {
                        prop_assert!(res.is_ok());
                        model_avail -= bytes;
                        model_consumed += bytes;
                    }
                }
            }
            prop_assert_eq!(fc.available_credit(), model_avail);
            prop_assert_eq!(fc.total_granted(), model_granted);
            prop_assert_eq!(fc.total_consumed(), model_consumed);
            prop_assert_eq!(fc.is_paused(), model_paused);
            prop_assert_eq!(fc.total_granted() - fc.total_consumed(), fc.available_credit());
            prop_assert!(fc.available_credit() <= max_window);
        }
    }

    #[test]
    fn bulk_sync_session_enforces_snapshot_before_delta_and_monotonicity(
        epoch1 in 0u64..1000u64,
        head1 in 0u64..1000u64,
        delta1 in 0u64..500u64,
        epoch_bump in 1u64..100u64,
        head2 in 0u64..1000u64,
    ) {
        let mut session = BulkSyncSession::new(32);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);
        prop_assert!(session.apply_delta(epoch1, head1, head1 + delta1).is_err());

        session.apply_snapshot(epoch1, head1).unwrap();
        prop_assert_eq!(session.state(), BulkSyncState::Synced { epoch: epoch1, head_seq: head1 });

        // Regression within same epoch is rejected.
        if head1 > 0 {
            prop_assert!(session.apply_snapshot(epoch1, head1 - 1).is_err());
        }
        if epoch1 > 0 {
            prop_assert!(session.apply_snapshot(epoch1 - 1, u64::MAX).is_err());
        }

        // Contiguous delta advances head_seq; wrong epoch or non-contiguous base fails.
        prop_assert!(session.apply_delta(epoch1 + 1, head1, head1 + delta1).is_err());
        prop_assert!(session.apply_delta(epoch1, head1 + 1, head1 + 1 + delta1).is_err());
        session.apply_delta(epoch1, head1, head1 + delta1).unwrap();
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch: epoch1,
                head_seq: head1 + delta1,
            }
        );

        // Advancing epoch clears existing cursors.
        let cursor = StreamingCursor {
            cursor_id: 1,
            token: [0xAB; 32],
            frontier_seq: head1 + delta1,
            offset: 0,
            limit: 16,
            has_more: true,
        };
        session.open_cursor(cursor).unwrap();
        session.apply_snapshot(epoch1 + epoch_bump, head2).unwrap();
        prop_assert!(session.advance_cursor(1, [0xAB; 32], 0, 16, 100).is_err());
    }

    #[test]
    fn bulk_sync_cursor_pagination_advances_monotonically_and_evicts_at_end(
        max_limit in 1u32..=64u32,
        total_items in 1u64..=300u64,
        page_limits in prop::collection::vec(1u32..=64u32, 1..=30),
        token in any::<[u8; 32]>(),
        cursor_id in any::<u64>(),
    ) {
        let mut session = BulkSyncSession::new(max_limit);
        session.apply_snapshot(1, 10).unwrap();

        let init_limit = 1u32.min(max_limit);
        let cursor = StreamingCursor {
            cursor_id,
            token,
            frontier_seq: 10,
            offset: 0,
            limit: init_limit,
            has_more: true,
        };
        session.open_cursor(cursor.clone()).unwrap();
        // Duplicate cursor_id rejected.
        prop_assert!(session.open_cursor(cursor).is_err());

        // Wrong token rejected without mutating cursor.
        let mut bad_token = token;
        bad_token[0] ^= 0xFF;
        prop_assert!(session.advance_cursor(cursor_id, bad_token, 0, init_limit, total_items).is_err());

        // Limit 0 or > max_limit rejected.
        prop_assert!(session.advance_cursor(cursor_id, token, 0, 0, total_items).is_err());
        prop_assert!(session.advance_cursor(cursor_id, token, 0, max_limit + 1, total_items).is_err());

        let mut offset = 0u64;
        let mut exhausted = false;
        for raw_lim in page_limits {
            let lim = ((raw_lim - 1) % max_limit) + 1;
            if exhausted {
                prop_assert!(session.advance_cursor(cursor_id, token, offset, lim, total_items).is_err());
                break;
            }
            let updated = session
                .advance_cursor(cursor_id, token, offset, lim, total_items)
                .unwrap();
            let expected_next = offset.saturating_add(u64::from(lim)).min(total_items);
            prop_assert_eq!(updated.offset, expected_next);
            prop_assert_eq!(updated.has_more, expected_next < total_items);
            offset = expected_next;
            if !updated.has_more {
                exhausted = true;
            }
        }
    }

    #[test]
    fn gpu_work_commit_sign_verify_serde_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in any::<u64>(),
        result_seq in any::<u64>(),
        timestamp_ms in any::<u64>(),
        tamper_field in 0u8..7u8,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let commit = sign_gpu_commit(
            &key,
            work_id,
            job_digest,
            output_digest,
            base_epoch,
            result_seq,
            timestamp_ms,
        )
        .unwrap();
        prop_assert!(verify_gpu_commit(&commit).is_ok());
        prop_assert_eq!(
            gpu_commit_signing_digest(&commit).unwrap(),
            gpu_commit_signing_digest(&commit).unwrap()
        );

        // Postcard round-trip via custom sig64_serde.
        let bytes = postcard::to_allocvec(&commit).unwrap();
        let decoded: GpuWorkCommit = postcard::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &commit);
        prop_assert!(verify_gpu_commit(&decoded).is_ok());

        // Single-bit tamper on any covered field or signature fails verification.
        let mut tampered = commit;
        match tamper_field {
            0 => tampered.work_id ^= 1,
            1 => tampered.job_digest[0] ^= 1,
            2 => tampered.output_digest[31] ^= 1,
            3 => tampered.base_epoch ^= 1,
            4 => tampered.result_seq ^= 1,
            5 => tampered.timestamp_ms ^= 1,
            _ => tampered.signature[0] ^= 1,
        }
        prop_assert!(verify_gpu_commit(&tampered).is_err());
    }

    #[test]
    fn gpu_commit_ledger_enforces_strictly_increasing_seq_per_worker_and_epoch(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        epoch in 0u64..100u64,
        seqs in prop::collection::vec(0u64..50u64, 1..=20),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut ledger = GpuCommitLedger::new();
        let mut last_a: Option<u64> = None;

        for (idx, seq) in seqs.into_iter().enumerate() {
            let commit = sign_gpu_commit(
                &key_a,
                idx as u64,
                [1; 32],
                [2; 32],
                epoch,
                seq,
                1_000 + idx as u64,
            )
            .unwrap();
            let res = ledger.admit(&commit);
            if last_a.is_some_and(|prev| seq <= prev) {
                prop_assert!(res.is_err());
            } else {
                prop_assert!(res.is_ok());
                last_a = Some(seq);
            }
        }

        // Different epoch on same worker is independent.
        let next_epoch_commit = sign_gpu_commit(&key_a, 999, [1; 32], [2; 32], epoch + 1, 0, 2_000).unwrap();
        prop_assert!(ledger.admit(&next_epoch_commit).is_ok());

        // Different worker on same epoch is independent (unless seeds collided).
        if key_a.verifying_key() != key_b.verifying_key() {
            let worker_b_commit = sign_gpu_commit(&key_b, 999, [1; 32], [2; 32], epoch, 0, 2_000).unwrap();
            prop_assert!(ledger.admit(&worker_b_commit).is_ok());
        }
    }
}

#[test]
fn bulk_sync_cursor_cap_enforced() {
    let mut session = BulkSyncSession::new(16);
    session.apply_snapshot(1, 0).unwrap();
    for id in 0..DEFAULT_MAX_CURSORS {
        let c = StreamingCursor {
            cursor_id: id as u64,
            token: [0; 32],
            frontier_seq: 0,
            offset: 0,
            limit: 1,
            has_more: true,
        };
        session.open_cursor(c).unwrap();
    }
    let overflow = StreamingCursor {
        cursor_id: DEFAULT_MAX_CURSORS as u64,
        token: [0; 32],
        frontier_seq: 0,
        offset: 0,
        limit: 1,
        has_more: true,
    };
    assert!(session.open_cursor(overflow).is_err());
}
