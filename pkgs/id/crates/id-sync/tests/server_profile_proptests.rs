//! Property-based tests for `id_sync::server_profile` covering canonical
//! `ChunkHeader` codec invariants, `FlowController` credit conservation and
//! backpressure state transitions, `GpuWorkCommit` Ed25519 sign/verify/tamper
//! resistance, `GpuCommitLedger` per-(worker, epoch) monotonicity, and
//! `ChunkReassembler` bounds (Refs #4406, Refs #20785).

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, ChunkReassembler, FlowController, GpuCommitLedger,
    GpuWorkCommit, ReassemblerLimits, ServerProfileError, gpu_commit_signing_digest,
    sign_gpu_commit, verify_gpu_commit,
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
    Grant { bytes: u64, pause: bool },
    Consume(u64),
}

fn arb_flow_op() -> impl Strategy<Value = FlowOp> {
    prop_oneof![
        (0_u64..2_048_u64, any::<bool>()).prop_map(|(bytes, pause)| FlowOp::Grant { bytes, pause }),
        (0_u64..2_048_u64).prop_map(FlowOp::Consume),
    ]
}

proptest! {
    #[test]
    fn chunk_header_canonical_roundtrip_and_trailing_byte_rejection(
        header in arb_chunk_header(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = match header.encode_canonical() {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "encode_canonical failed: {err}");
                unreachable!()
            }
        };
        let decoded = match ChunkHeader::decode_canonical(&encoded) {
            Ok(h) => h,
            Err(err) => {
                prop_assert!(false, "decode_canonical failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(&decoded, &header);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&with_trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));

        if encoded.len() > 1 {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(matches!(
                ChunkHeader::decode_canonical(truncated),
                Err(ServerProfileError::InvalidChunkHeader(_))
            ));
        }
    }

    #[test]
    fn flow_controller_rejects_invalid_initial_bounds(
        stream_id in any::<u64>(),
        max_window in 0_u64..10_000_u64,
        extra in 1_u64..10_000_u64,
    ) {
        prop_assert!(matches!(
            FlowController::new(stream_id, 0, 0),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));
        let over = max_window.saturating_add(extra);
        if over > max_window {
            prop_assert!(matches!(
                FlowController::new(stream_id, over, max_window),
                Err(ServerProfileError::InvalidBackpressure(_))
            ));
        }
    }

    #[test]
    fn flow_controller_preserves_credit_conservation_across_arbitrary_ops(
        stream_id in any::<u64>(),
        max_window in 1_u64..8_192_u64,
        initial_ratio in 0_u64..=100_u64,
        ops in prop::collection::vec(arb_flow_op(), 0..48),
    ) {
        let initial = max_window.saturating_mul(initial_ratio) / 100;
        let mut fc = match FlowController::new(stream_id, initial, max_window) {
            Ok(fc) => fc,
            Err(err) => {
                prop_assert!(false, "FlowController::new failed: {err}");
                unreachable!()
            }
        };

        for op in ops {
            let before = fc.clone();
            match op {
                FlowOp::Grant { bytes, pause } => {
                    let credit = BackpressureCredit {
                        stream_id,
                        grant_bytes: bytes,
                        pause,
                    };
                    let res = fc.apply_credit(&credit);
                    if before.available_credit().checked_add(bytes).is_some_and(|n| n <= max_window) {
                        prop_assert!(res.is_ok());
                        prop_assert_eq!(fc.is_paused(), pause);
                    } else {
                        prop_assert!(matches!(res, Err(ServerProfileError::InvalidBackpressure(_))));
                        prop_assert_eq!(&fc, &before);
                    }
                }
                FlowOp::Consume(bytes) => {
                    let res = fc.try_consume(bytes);
                    if before.is_paused() {
                        prop_assert_eq!(res, Err(ServerProfileError::Paused { stream_id }));
                        prop_assert_eq!(&fc, &before);
                    } else if bytes > before.available_credit() {
                        prop_assert_eq!(
                            res,
                            Err(ServerProfileError::WindowExhausted {
                                stream_id,
                                needed: bytes,
                                available: before.available_credit(),
                            })
                        );
                        prop_assert_eq!(&fc, &before);
                    } else {
                        prop_assert!(res.is_ok());
                    }
                }
            }

            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(
                fc.available_credit().saturating_add(fc.total_consumed()),
                fc.total_granted()
            );
        }
    }

    #[test]
    fn flow_controller_rejects_mismatched_stream_id_without_mutation(
        stream_id in any::<u64>(),
        other_stream in any::<u64>(),
        grant_bytes in 0_u64..1_024_u64,
        pause in any::<bool>(),
    ) {
        prop_assume!(stream_id != other_stream);
        let mut fc = match FlowController::new(stream_id, 512, 2_048) {
            Ok(fc) => fc,
            Err(err) => {
                prop_assert!(false, "FlowController::new failed: {err}");
                unreachable!()
            }
        };
        let before = fc.clone();
        let credit = BackpressureCredit {
            stream_id: other_stream,
            grant_bytes,
            pause,
        };
        prop_assert!(matches!(
            fc.apply_credit(&credit),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));
        prop_assert_eq!(&fc, &before);
    }

    #[test]
    fn gpu_commit_sign_verify_digest_and_tamper_resistance(
        seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in any::<u64>(),
        result_seq in any::<u64>(),
        timestamp_ms in any::<u64>(),
        tamper_sig_idx in 0_usize..64_usize,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let commit = match sign_gpu_commit(
            &signing_key,
            work_id,
            job_digest,
            output_digest,
            base_epoch,
            result_seq,
            timestamp_ms,
        ) {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "sign_gpu_commit failed: {err}");
                unreachable!()
            }
        };

        prop_assert!(verify_gpu_commit(&commit).is_ok());
        let d1 = gpu_commit_signing_digest(&commit);
        let d2 = gpu_commit_signing_digest(&commit);
        prop_assert_eq!(d1, d2);

        // JSON round-trip preserves validity.
        let encoded = match serde_json::to_vec(&commit) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "serde_json::to_vec failed: {err}");
                unreachable!()
            }
        };
        let decoded: GpuWorkCommit = match serde_json::from_slice(&encoded) {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "serde_json::from_slice failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(&decoded, &commit);
        prop_assert!(verify_gpu_commit(&decoded).is_ok());

        // Mutating work_id invalidates signature.
        let mut bad_work = commit.clone();
        bad_work.work_id = bad_work.work_id.wrapping_add(1);
        prop_assert!(matches!(
            verify_gpu_commit(&bad_work),
            Err(ServerProfileError::GpuCommit(_))
        ));

        // Mutating any signature byte invalidates signature.
        let mut bad_sig = commit;
        bad_sig.signature[tamper_sig_idx] ^= 0x01;
        prop_assert!(matches!(
            verify_gpu_commit(&bad_sig),
            Err(ServerProfileError::GpuCommit(_))
        ));
    }

    #[test]
    fn gpu_commit_ledger_enforces_strictly_increasing_seq_per_worker_epoch(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        epoch_a in any::<u64>(),
        epoch_b in any::<u64>(),
        seqs in prop::collection::vec(0_u64..100_u64, 1..20),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut ledger = GpuCommitLedger::new();

        let mut high_water: Option<u64> = None;
        for (idx, seq) in seqs.iter().copied().enumerate() {
            let work_id = u64::try_from(idx).unwrap_or(u64::MAX);
            let commit = match sign_gpu_commit(
                &key_a,
                work_id,
                [1_u8; 32],
                [2_u8; 32],
                epoch_a,
                seq,
                1_000_u64.saturating_add(work_id),
            ) {
                Ok(c) => c,
                Err(err) => {
                    prop_assert!(false, "sign_gpu_commit failed: {err}");
                    unreachable!()
                }
            };
            let res = ledger.admit(&commit);
            let should_admit = high_water.is_none_or(|prev| seq > prev);
            if should_admit {
                prop_assert!(res.is_ok());
                high_water = Some(seq);
            } else {
                prop_assert!(matches!(res, Err(ServerProfileError::GpuCommit(_))));
            }
        }

        // Distinct (worker, epoch) tracks its own independent sequence starting at 0.
        let distinct_key_or_epoch =
            key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes()
                || epoch_a != epoch_b;
        if distinct_key_or_epoch {
            let independent = match sign_gpu_commit(
                &key_b,
                999,
                [3_u8; 32],
                [4_u8; 32],
                epoch_b,
                0,
                2_000,
            ) {
                Ok(c) => c,
                Err(err) => {
                    prop_assert!(false, "sign_gpu_commit failed: {err}");
                    unreachable!()
                }
            };
            prop_assert!(ledger.admit(&independent).is_ok());
        }
    }

    #[test]
    fn reassembler_initial_state_and_empty_eviction(now_ms in any::<u64>()) {
        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.evict_expired(now_ms), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
    }
}
