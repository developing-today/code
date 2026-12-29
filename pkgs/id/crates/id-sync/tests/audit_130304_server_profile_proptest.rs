//! Property-based integration tests for `id_sync::server_profile` (Crate Audit 1A).
//!
//! Covers canonical `ChunkHeader` round-trip and trailing-byte rejection,
//! `FlowController` credit conservation, pause/window-exhaustion enforcement,
//! and overflow guards, `BulkSyncSession` snapshot-before-delta ordering and
//! cursor pagination bounds, plus `GpuWorkCommit` signing, tamper detection,
//! and `GpuCommitLedger` per-worker monotonic sequence enforcement.

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, DEFAULT_MAX_CURSORS,
    FlowController, GpuCommitLedger, ServerProfileError, StreamingCursor,
    gpu_commit_signing_digest, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn arb_chunk_header() -> impl Strategy<Value = ChunkHeader> {
    (
        any::<u64>(),
        any::<u32>(),
        1_u32..=4096_u32,
        1_u64..=16_777_216_u64,
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
    )
        .prop_map(
            |(stream_id, raw_index, total_chunks, total_bytes, full_blake3, chunk_blake3)| {
                let chunk_index = raw_index % total_chunks;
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

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `ChunkHeader` canonical postcard encoding round-trips losslessly and
    /// rejects any appended trailing bytes.
    #[test]
    fn chunk_header_canonical_round_trip_and_trailing_rejection(
        header in arb_chunk_header(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let Ok(encoded) = header.encode_canonical() else {
            return Err(TestCaseError::fail("encode_canonical failed"));
        };
        let Ok(decoded) = ChunkHeader::decode_canonical(&encoded) else {
            return Err(TestCaseError::fail("decode_canonical failed"));
        };
        prop_assert_eq!(&decoded, &header);

        let Ok(reencoded) = decoded.encode_canonical() else {
            return Err(TestCaseError::fail("re-encode failed"));
        };
        prop_assert_eq!(&reencoded, &encoded);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        let err = ChunkHeader::decode_canonical(&with_trailing);
        prop_assert!(matches!(err, Err(ServerProfileError::InvalidChunkHeader(_))));
    }

    /// `FlowController` preserves credit conservation
    /// (`available_credit + total_consumed == total_granted`), enforces the
    /// window ceiling, honors pause/unpause, and leaves state intact on error.
    #[test]
    fn flow_controller_credit_conservation_and_pause_invariants(
        stream_id in any::<u64>(),
        max_window in 1_u64..=1_000_000_u64,
        init_frac in 0_u64..=100_u64,
        ops in prop::collection::vec((0_u8..4_u8, 0_u64..=50_000_u64, any::<bool>()), 1..=40),
    ) {
        let initial = (max_window.saturating_mul(init_frac)) / 100;
        let Ok(mut fc) = FlowController::new(stream_id, initial, max_window) else {
            return Err(TestCaseError::fail("FlowController::new failed for valid bounds"));
        };
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        for (tag, amount, pause_flag) in ops {
            let snap = fc.clone();
            match tag {
                0 => {
                    let credit = BackpressureCredit {
                        stream_id,
                        grant_bytes: amount,
                        pause: pause_flag,
                    };
                    let res = fc.apply_credit(&credit);
                    let within_cap = snap
                        .available_credit()
                        .checked_add(amount)
                        .is_some_and(|next| next <= max_window);
                    let granted_ok = snap.total_granted().checked_add(amount).is_some();
                    if within_cap && granted_ok {
                        prop_assert!(res.is_ok());
                        prop_assert_eq!(fc.is_paused(), pause_flag);
                    } else {
                        prop_assert!(matches!(res, Err(ServerProfileError::InvalidBackpressure(_))));
                        prop_assert_eq!(&fc, &snap);
                    }
                }
                1 => {
                    let wrong_stream = stream_id.wrapping_add(1);
                    let credit = BackpressureCredit {
                        stream_id: wrong_stream,
                        grant_bytes: amount,
                        pause: pause_flag,
                    };
                    let res = fc.apply_credit(&credit);
                    prop_assert!(matches!(res, Err(ServerProfileError::InvalidBackpressure(_))));
                    prop_assert_eq!(&fc, &snap);
                }
                _ => {
                    let res = fc.try_consume(amount);
                    if snap.is_paused() {
                        prop_assert_eq!(res, Err(ServerProfileError::Paused { stream_id }));
                        prop_assert_eq!(&fc, &snap);
                    } else if amount > snap.available_credit() {
                        prop_assert_eq!(
                            res,
                            Err(ServerProfileError::WindowExhausted {
                                stream_id,
                                needed: amount,
                                available: snap.available_credit(),
                            })
                        );
                        prop_assert_eq!(&fc, &snap);
                    } else {
                        prop_assert!(res.is_ok());
                    }
                }
            }

            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(
                fc.available_credit().checked_add(fc.total_consumed()),
                Some(fc.total_granted())
            );
        }
    }

    /// `FlowController::new` rejects zero `max_window_bytes` and
    /// `initial_credit > max_window_bytes`, and `apply_credit` rejects `u64::MAX` overflow.
    #[test]
    fn flow_controller_boundary_and_overflow_guards(
        stream_id in any::<u64>(),
        initial in 1_u64..=10_000_u64,
    ) {
        prop_assert!(matches!(
            FlowController::new(stream_id, 0, 0),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));
        prop_assert!(matches!(
            FlowController::new(stream_id, initial, initial.saturating_sub(1)),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));

        let Ok(mut fc) = FlowController::new(stream_id, 1, u64::MAX) else {
            return Err(TestCaseError::fail("max window u64::MAX should succeed"));
        };
        let overflow_credit = BackpressureCredit {
            stream_id,
            grant_bytes: u64::MAX,
            pause: false,
        };
        prop_assert!(matches!(
            fc.apply_credit(&overflow_credit),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));
        prop_assert_eq!(fc.available_credit(), 1);
    }

    /// `BulkSyncSession` enforces snapshot-before-delta ordering, monotonic
    /// epoch/sequence progression, cursor limit bounds, token/offset matching,
    /// epoch-advance cursor invalidation, and cursor auto-removal at completion.
    #[test]
    fn bulk_sync_session_ordering_and_cursor_lifecycle(
        max_limit in 1_u32..=64_u32,
        epoch in 0_u64..=100_000_u64,
        head_seq in 0_u64..=100_000_u64,
        delta_span in 0_u64..=5_000_u64,
        cursor_id in any::<u64>(),
        token in any::<[u8; 32]>(),
        total_items in 1_u64..=500_u64,
    ) {
        let mut session = BulkSyncSession::new(max_limit);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);

        // Delta and cursor open must fail closed before any snapshot.
        prop_assert!(matches!(
            session.apply_delta(epoch, head_seq, head_seq),
            Err(ServerProfileError::BulkSync(_))
        ));
        let cursor = StreamingCursor {
            cursor_id,
            token,
            frontier_seq: head_seq,
            offset: 0,
            limit: max_limit,
            has_more: true,
        };
        prop_assert!(matches!(
            session.open_cursor(cursor.clone()),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Commit initial snapshot and verify contiguous delta advance.
        prop_assert!(session.apply_snapshot(epoch, head_seq).is_ok());
        prop_assert_eq!(session.state(), BulkSyncState::Synced { epoch, head_seq });

        let next_head = head_seq.saturating_add(delta_span);
        prop_assert!(session.apply_delta(epoch, head_seq, next_head).is_ok());
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: next_head,
            }
        );

        // Non-contiguous delta or wrong epoch must fail without mutating state.
        prop_assert!(matches!(
            session.apply_delta(epoch.wrapping_add(1), next_head, next_head),
            Err(ServerProfileError::BulkSync(_))
        ));
        if next_head > 0 {
            prop_assert!(matches!(
                session.apply_delta(epoch, next_head.saturating_sub(1), next_head),
                Err(ServerProfileError::BulkSync(_))
            ));
        }

        // Open cursor: reject limit 0, > max_limit, and duplicate cursor_id.
        let zero_limit = StreamingCursor {
            limit: 0,
            ..cursor.clone()
        };
        prop_assert!(matches!(
            session.open_cursor(zero_limit),
            Err(ServerProfileError::BulkSync(_))
        ));
        let over_limit = StreamingCursor {
            limit: max_limit.saturating_add(1),
            ..cursor.clone()
        };
        prop_assert!(matches!(
            session.open_cursor(over_limit),
            Err(ServerProfileError::BulkSync(_))
        ));

        prop_assert!(session.open_cursor(cursor.clone()).is_ok());
        prop_assert!(matches!(
            session.open_cursor(cursor),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Wrong token must fail.
        let mut bad_token = token;
        bad_token[0] ^= 0x01;
        prop_assert!(matches!(
            session.advance_cursor(cursor_id, bad_token, 0, max_limit, total_items),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Walk cursor to completion and verify it is removed once `has_more` is false.
        let mut offset = 0_u64;
        while offset < total_items {
            let Ok(updated) =
                session.advance_cursor(cursor_id, token, offset, max_limit, total_items)
            else {
                return Err(TestCaseError::fail("valid advance_cursor failed"));
            };
            let expected_next = offset.saturating_add(u64::from(max_limit)).min(total_items);
            prop_assert_eq!(updated.offset, expected_next);
            prop_assert_eq!(updated.has_more, expected_next < total_items);
            offset = expected_next;
        }

        // Further advance after completion must fail because cursor was removed.
        prop_assert!(matches!(
            session.advance_cursor(cursor_id, token, offset, max_limit, total_items),
            Err(ServerProfileError::BulkSync(_))
        ));

        // Advancing epoch invalidates newly opened cursors.
        let cursor2 = StreamingCursor {
            cursor_id: cursor_id.wrapping_add(1),
            token,
            frontier_seq: next_head,
            offset: 0,
            limit: max_limit,
            has_more: true,
        };
        prop_assert!(session.open_cursor(cursor2).is_ok());
        if let Some(next_epoch) = epoch.checked_add(1) {
            prop_assert!(session.apply_snapshot(next_epoch, 0).is_ok());
            prop_assert!(matches!(
                session.advance_cursor(
                    cursor_id.wrapping_add(1),
                    token,
                    0,
                    max_limit,
                    total_items
                ),
                Err(ServerProfileError::BulkSync(_))
            ));
        }
    }

    /// `BulkSyncSession` enforces `DEFAULT_MAX_CURSORS` cap cleanly.
    #[test]
    fn bulk_sync_session_enforces_max_active_cursors(token in any::<[u8; 32]>()) {
        let mut session = BulkSyncSession::new(8);
        prop_assert!(session.apply_snapshot(1, 0).is_ok());
        for idx in 0..DEFAULT_MAX_CURSORS {
            let Ok(cid) = u64::try_from(idx) else {
                return Err(TestCaseError::fail("cursor index conversion failed"));
            };
            let cursor = StreamingCursor {
                cursor_id: cid,
                token,
                frontier_seq: 0,
                offset: 0,
                limit: 8,
                has_more: true,
            };
            prop_assert!(session.open_cursor(cursor).is_ok());
        }
        let Ok(overflow_id) = u64::try_from(DEFAULT_MAX_CURSORS) else {
            return Err(TestCaseError::fail("overflow cursor id conversion failed"));
        };
        let extra = StreamingCursor {
            cursor_id: overflow_id,
            token,
            frontier_seq: 0,
            offset: 0,
            limit: 8,
            has_more: true,
        };
        prop_assert!(matches!(
            session.open_cursor(extra),
            Err(ServerProfileError::BulkSync(_))
        ));
    }

    /// `sign_gpu_commit` produces strictly verifiable commits whose digest is
    /// deterministic, rejects any single-field tamper, and `GpuCommitLedger`
    /// enforces strictly increasing `result_seq` per `(worker_pubkey, base_epoch)`.
    #[test]
    fn gpu_commit_sign_verify_tamper_and_ledger_monotonicity(
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in 0_u64..=100_000_u64,
        seq1 in 0_u64..=100_000_u64,
        seq_step in 1_u64..=1_000_u64,
        timestamp_ms in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let Ok(commit1) = sign_gpu_commit(
            &signing_key,
            work_id,
            job_digest,
            output_digest,
            base_epoch,
            seq1,
            timestamp_ms,
        ) else {
            return Err(TestCaseError::fail("sign_gpu_commit failed"));
        };

        prop_assert!(verify_gpu_commit(&commit1).is_ok());
        let Ok(d1) = gpu_commit_signing_digest(&commit1) else {
            return Err(TestCaseError::fail("signing digest failed"));
        };
        let Ok(d2) = gpu_commit_signing_digest(&commit1) else {
            return Err(TestCaseError::fail("second signing digest failed"));
        };
        prop_assert_eq!(d1, d2);

        // Tampering any signed field or signature must fail verification.
        let mut bad_work = commit1.clone();
        bad_work.work_id = bad_work.work_id.wrapping_add(1);
        prop_assert!(matches!(
            verify_gpu_commit(&bad_work),
            Err(ServerProfileError::GpuCommit(_))
        ));

        let mut bad_output = commit1.clone();
        bad_output.output_digest[0] ^= 0x80;
        prop_assert!(matches!(
            verify_gpu_commit(&bad_output),
            Err(ServerProfileError::GpuCommit(_))
        ));

        let mut bad_sig = commit1.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert!(matches!(
            verify_gpu_commit(&bad_sig),
            Err(ServerProfileError::GpuCommit(_))
        ));

        // Ledger admits first commit, rejects replay/regression, accepts strictly greater seq.
        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&commit1).is_ok());
        prop_assert!(matches!(
            ledger.admit(&commit1),
            Err(ServerProfileError::GpuCommit(_))
        ));

        let seq2 = seq1.saturating_add(seq_step);
        let Ok(commit2) = sign_gpu_commit(
            &signing_key,
            work_id.wrapping_add(1),
            job_digest,
            output_digest,
            base_epoch,
            seq2,
            timestamp_ms,
        ) else {
            return Err(TestCaseError::fail("second sign_gpu_commit failed"));
        };
        if seq2 > seq1 {
            prop_assert!(ledger.admit(&commit2).is_ok());
        }

        // Distinct epoch for the same worker starts its own sequence lineage.
        let Ok(commit_next_epoch) = sign_gpu_commit(
            &signing_key,
            work_id,
            job_digest,
            output_digest,
            base_epoch.wrapping_add(1),
            0,
            timestamp_ms,
        ) else {
            return Err(TestCaseError::fail("next epoch sign_gpu_commit failed"));
        };
        prop_assert!(ledger.admit(&commit_next_epoch).is_ok());

        // Distinct worker at the same epoch starts its own sequence lineage.
        if other_key_bytes != key_bytes {
            let other_key = SigningKey::from_bytes(&other_key_bytes);
            let Ok(other_commit) = sign_gpu_commit(
                &other_key,
                work_id,
                job_digest,
                output_digest,
                base_epoch,
                0,
                timestamp_ms,
            ) else {
                return Err(TestCaseError::fail("other worker sign_gpu_commit failed"));
            };
            prop_assert!(ledger.admit(&other_commit).is_ok());
        }
    }
}
