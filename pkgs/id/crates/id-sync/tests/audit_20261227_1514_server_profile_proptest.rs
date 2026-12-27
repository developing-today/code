//! Property-based tests for `id_sync::server_profile` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers canonical `ChunkHeader` round-trips and trailing-byte rejection,
//! `FlowController` credit conservation and pause/exhaustion/overflow guards,
//! `BackpressureCredit` serde round-trips, `GpuWorkCommit` signing, strict
//! verification, tamper rejection, serde round-trips, and `GpuCommitLedger`
//! monotonic `result_seq` admission per `(worker_pubkey, base_epoch)`.

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, FlowController, GpuCommitLedger, GpuWorkCommit,
    ServerProfileError, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum FlowOp {
    Grant {
        wrong_stream: bool,
        grant_bytes: u64,
        pause: bool,
    },
    Consume {
        bytes: u64,
    },
}

fn arb_flow_op() -> impl Strategy<Value = FlowOp> {
    prop_oneof![
        (any::<bool>(), 0_u64..=4_096_u64, any::<bool>()).prop_map(
            |(wrong_stream, grant_bytes, pause)| FlowOp::Grant {
                wrong_stream,
                grant_bytes,
                pause,
            }
        ),
        (0_u64..=4_096_u64).prop_map(|bytes| FlowOp::Consume { bytes }),
    ]
}

proptest! {
    #[test]
    fn chunk_header_canonical_roundtrip_and_trailing_bytes_rejected(
        stream_id in any::<u64>(),
        chunk_index in any::<u32>(),
        total_chunks in 1_u32..=u32::MAX,
        total_bytes in 1_u64..=u64::MAX,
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
        let encoded = match header.encode_canonical() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        let decoded = match ChunkHeader::decode_canonical(&encoded) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &header);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        let trailing_res = ChunkHeader::decode_canonical(&with_trailing);
        prop_assert!(matches!(
            trailing_res,
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn flow_controller_rejects_invalid_initial_window(
        stream_id in any::<u64>(),
        max_window in 1_u64..=100_000_u64,
        excess in 1_u64..=10_000_u64,
    ) {
        let zero_window = FlowController::new(stream_id, 0, 0);
        prop_assert!(matches!(
            zero_window,
            Err(ServerProfileError::InvalidBackpressure(_))
        ));

        let initial_too_large = max_window.saturating_add(excess);
        if initial_too_large > max_window {
            let err = FlowController::new(stream_id, initial_too_large, max_window);
            prop_assert!(matches!(
                err,
                Err(ServerProfileError::InvalidBackpressure(_))
            ));
        }
    }

    #[test]
    fn flow_controller_conserves_credits_and_enforces_bounds(
        stream_id in any::<u64>(),
        max_window in 1_u64..=8_192_u64,
        init_frac in 0_u64..=8_192_u64,
        ops in prop::collection::vec(arb_flow_op(), 0..=32),
    ) {
        let initial_credit = init_frac % (max_window.saturating_add(1));
        let mut fc = match FlowController::new(stream_id, initial_credit, max_window) {
            Ok(ctrl) => ctrl,
            Err(err) => return Err(TestCaseError::fail(format!("new failed: {err}"))),
        };

        prop_assert_eq!(fc.available_credit(), initial_credit);
        prop_assert_eq!(fc.total_granted(), initial_credit);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        for op in ops {
            let prev_avail = fc.available_credit();
            let prev_granted = fc.total_granted();
            let prev_consumed = fc.total_consumed();
            let prev_paused = fc.is_paused();

            match op {
                FlowOp::Grant {
                    wrong_stream,
                    grant_bytes,
                    pause,
                } => {
                    let target_stream = if wrong_stream {
                        stream_id.wrapping_add(1)
                    } else {
                        stream_id
                    };
                    let credit = BackpressureCredit {
                        stream_id: target_stream,
                        grant_bytes,
                        pause,
                    };
                    let res = fc.apply_credit(&credit);
                    if wrong_stream {
                        prop_assert!(matches!(
                            res,
                            Err(ServerProfileError::InvalidBackpressure(_))
                        ));
                        prop_assert_eq!(fc.available_credit(), prev_avail);
                        prop_assert_eq!(fc.total_granted(), prev_granted);
                        prop_assert_eq!(fc.is_paused(), prev_paused);
                    } else {
                        let expected_next = prev_avail.checked_add(grant_bytes);
                        let expected_total = prev_granted.checked_add(grant_bytes);
                        match (expected_next, expected_total) {
                            (Some(next), Some(total)) if next <= max_window => {
                                prop_assert!(res.is_ok());
                                prop_assert_eq!(fc.available_credit(), next);
                                prop_assert_eq!(fc.total_granted(), total);
                                prop_assert_eq!(fc.is_paused(), pause);
                            }
                            _ => {
                                prop_assert!(matches!(
                                    res,
                                    Err(ServerProfileError::InvalidBackpressure(_))
                                ));
                                prop_assert_eq!(fc.available_credit(), prev_avail);
                                prop_assert_eq!(fc.total_granted(), prev_granted);
                                prop_assert_eq!(fc.is_paused(), prev_paused);
                            }
                        }
                    }
                }
                FlowOp::Consume { bytes } => {
                    let res = fc.try_consume(bytes);
                    if prev_paused {
                        prop_assert_eq!(res, Err(ServerProfileError::Paused { stream_id }));
                        prop_assert_eq!(fc.available_credit(), prev_avail);
                        prop_assert_eq!(fc.total_consumed(), prev_consumed);
                    } else if bytes > prev_avail {
                        prop_assert_eq!(
                            res,
                            Err(ServerProfileError::WindowExhausted {
                                stream_id,
                                needed: bytes,
                                available: prev_avail,
                            })
                        );
                        prop_assert_eq!(fc.available_credit(), prev_avail);
                        prop_assert_eq!(fc.total_consumed(), prev_consumed);
                    } else {
                        prop_assert!(res.is_ok());
                        prop_assert_eq!(fc.available_credit(), prev_avail - bytes);
                        prop_assert_eq!(fc.total_consumed(), prev_consumed + bytes);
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

    #[test]
    fn backpressure_credit_json_roundtrip(
        stream_id in any::<u64>(),
        grant_bytes in any::<u64>(),
        pause in any::<bool>(),
    ) {
        let credit = BackpressureCredit {
            stream_id,
            grant_bytes,
            pause,
        };
        let encoded = match serde_json::to_string(&credit) {
            Ok(json) => json,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: BackpressureCredit = match serde_json::from_str(&encoded) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, credit);
    }

    #[test]
    fn gpu_work_commit_sign_verify_tamper_and_serde_roundtrip(
        seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in any::<u64>(),
        result_seq in any::<u64>(),
        timestamp_ms in any::<u64>(),
        tamper_field in 0_u8..=5_u8,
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
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };

        prop_assert!(verify_gpu_commit(&commit).is_ok());

        let json = match serde_json::to_string(&commit) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("json encode failed: {err}"))),
        };
        let roundtrip: GpuWorkCommit = match serde_json::from_str(&json) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("json decode failed: {err}"))),
        };
        prop_assert_eq!(&roundtrip, &commit);
        prop_assert!(verify_gpu_commit(&roundtrip).is_ok());

        let mut tampered = commit;
        match tamper_field {
            0 => tampered.work_id = tampered.work_id.wrapping_add(1),
            1 => tampered.job_digest[0] ^= 0x01,
            2 => tampered.output_digest[0] ^= 0x01,
            3 => tampered.base_epoch = tampered.base_epoch.wrapping_add(1),
            4 => tampered.result_seq = tampered.result_seq.wrapping_add(1),
            _ => tampered.signature[0] ^= 0x01,
        }
        prop_assert!(matches!(
            verify_gpu_commit(&tampered),
            Err(ServerProfileError::GpuCommit(_))
        ));
    }

    #[test]
    fn gpu_commit_ledger_enforces_strictly_increasing_seq_per_worker_epoch(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        epoch_a in 0_u64..=10_000_u64,
        seq_start in 0_u64..=10_000_u64,
        step in 1_u64..=500_u64,
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut ledger = GpuCommitLedger::new();

        let first = match sign_gpu_commit(&key_a, 1, job_digest, output_digest, epoch_a, seq_start, 100) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign first failed: {err}"))),
        };
        prop_assert!(ledger.admit(&first).is_ok());

        // Duplicate sequence for the same (worker, epoch) is rejected.
        prop_assert!(matches!(
            ledger.admit(&first),
            Err(ServerProfileError::GpuCommit(_))
        ));

        // Lower sequence (when available) is also rejected.
        if seq_start > 0 {
            let regressed = match sign_gpu_commit(
                &key_a,
                2,
                job_digest,
                output_digest,
                epoch_a,
                seq_start - 1,
                101,
            ) {
                Ok(c) => c,
                Err(err) => return Err(TestCaseError::fail(format!("sign regressed failed: {err}"))),
            };
            prop_assert!(matches!(
                ledger.admit(&regressed),
                Err(ServerProfileError::GpuCommit(_))
            ));
        }

        // Strictly advancing sequence is admitted.
        let next_seq = seq_start.saturating_add(step);
        if next_seq > seq_start {
            let advanced = match sign_gpu_commit(
                &key_a,
                3,
                job_digest,
                output_digest,
                epoch_a,
                next_seq,
                102,
            ) {
                Ok(c) => c,
                Err(err) => return Err(TestCaseError::fail(format!("sign advanced failed: {err}"))),
            };
            prop_assert!(ledger.admit(&advanced).is_ok());
        }

        // Different epoch for the same worker tracks its own sequence independently.
        let other_epoch = epoch_a.wrapping_add(1);
        let other_epoch_commit = match sign_gpu_commit(
            &key_a,
            4,
            job_digest,
            output_digest,
            other_epoch,
            0,
            103,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign other epoch failed: {err}"))),
        };
        prop_assert!(ledger.admit(&other_epoch_commit).is_ok());

        // Different worker on the original epoch tracks its own sequence independently.
        if key_b.verifying_key().to_bytes() != key_a.verifying_key().to_bytes() {
            let other_worker_commit = match sign_gpu_commit(
                &key_b,
                5,
                job_digest,
                output_digest,
                epoch_a,
                0,
                104,
            ) {
                Ok(c) => c,
                Err(err) => return Err(TestCaseError::fail(format!("sign other worker failed: {err}"))),
            };
            prop_assert!(ledger.admit(&other_worker_commit).is_ok());
        }
    }
}
