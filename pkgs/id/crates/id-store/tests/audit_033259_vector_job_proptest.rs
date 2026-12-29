#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::vector_job`.
//!
//! Covers:
//! - Attempt-budget floor (`max_attempts == 0` -> `1`) and empty initialization.
//! - Idempotent enqueue coalescing and fail-closed idempotency-key conflict rejection.
//! - Full `PipelineIdentity` isolation across all four identity fields.
//! - Fail-closed completion gate: unsigned artifacts, invalid signatures, and lineage
//!   mismatches never store vectors and keep the job in `JobPhase::Claimed`.
//! - Bounded retry budget and dead-letter transition.
//! - Phase-count accounting invariants across randomized queue operations.

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, ContentId, DerivedArtifact, EnqueueOutcome,
    IdempotencyKey, IndexOutcome, JobKey, JobPhase, PipelineIdentity, VectorJobError,
    VectorJobQueue,
};
use proptest::prelude::*;

struct PrefixVerifier {
    expected_signer: String,
    expected_sig_byte: u8,
}

impl ArtifactVerifier for PrefixVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        match &artifact.signature {
            Some(sig) => {
                sig.signer == self.expected_signer && sig.signature[0] == self.expected_sig_byte
            }
            None => false,
        }
    }
}

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_token() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z0-9._-]{1,12}").expect("valid regex")
}

fn arb_pipeline() -> impl Strategy<Value = PipelineIdentity> {
    (arb_token(), arb_token(), arb_token(), arb_token()).prop_map(
        |(provider, model, model_revision, preprocess_revision)| PipelineIdentity {
            provider,
            model,
            model_revision,
            preprocess_revision,
        },
    )
}

fn valid_artifact_for(key: &JobKey, digest: [u8; 32], signer: &str, sig_byte: u8) -> DerivedArtifact {
    let mut sig_bytes = [0_u8; 32];
    sig_bytes[0] = sig_byte;
    DerivedArtifact {
        content_id: key.content_id,
        source_version: key.source_version,
        pipeline: key.pipeline.clone(),
        vector_digest: digest,
        signature: Some(ArtifactSignature {
            signer: signer.to_owned(),
            signature: sig_bytes,
        }),
    }
}

#[derive(Debug, Clone)]
enum Op {
    Enqueue {
        content_idx: usize,
        version: u64,
        pipe_idx: usize,
        idem_seed: u8,
    },
    Claim {
        idx: usize,
    },
    Fail {
        idx: usize,
    },
    CompleteValid {
        idx: usize,
        digest_byte: u8,
    },
    CompleteUnsigned {
        idx: usize,
    },
    CompleteInvalidSig {
        idx: usize,
    },
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0_usize..3, 0_u64..4, 0_usize..3, 0_u8..16).prop_map(
            |(content_idx, version, pipe_idx, idem_seed)| Op::Enqueue {
                content_idx,
                version,
                pipe_idx,
                idem_seed,
            }
        ),
        (0_usize..16).prop_map(|idx| Op::Claim { idx }),
        (0_usize..16).prop_map(|idx| Op::Fail { idx }),
        (0_usize..16, any::<u8>()).prop_map(|(idx, digest_byte)| Op::CompleteValid {
            idx,
            digest_byte,
        }),
        (0_usize..16).prop_map(|idx| Op::CompleteUnsigned { idx }),
        (0_usize..16).prop_map(|idx| Op::CompleteInvalidSig { idx }),
    ]
}

proptest! {
    #[test]
    fn max_attempts_floor_and_empty_start(raw_max in 0_u32..10_000) {
        let queue = VectorJobQueue::new(raw_max);
        prop_assert_eq!(queue.max_attempts(), raw_max.max(1));
        prop_assert!(queue.is_empty());
        prop_assert_eq!(queue.job_count(), 0);
        prop_assert_eq!(queue.vector_count(), 0);
    }

    #[test]
    fn enqueue_idempotency_and_key_conflict_fail_closed(
        content_a in arb_id32(),
        content_b in arb_id32(),
        v_a in any::<u64>(),
        v_b in any::<u64>(),
        pipe_a in arb_pipeline(),
        pipe_b in arb_pipeline(),
        idem_1 in arb_id32(),
        idem_2 in arb_id32(),
    ) {
        let mut queue = VectorJobQueue::new(3);
        let first = queue
            .enqueue(content_a, v_a, pipe_a.clone(), idem_1)
            .expect("first enqueue succeeds");
        prop_assert!(first.is_queued());
        let key_a = first.key().clone();
        prop_assert_eq!(queue.job_count(), 1);

        // Same key + same idempotency key coalesces.
        let dup_same = queue
            .enqueue(content_a, v_a, pipe_a.clone(), idem_1)
            .expect("same-key duplicate coalesces");
        prop_assert!(dup_same.is_duplicate());
        prop_assert_eq!(dup_same.key(), &key_a);
        prop_assert_eq!(queue.job_count(), 1);

        // Same key + different idempotency key also coalesces.
        let dup_other_idem = queue
            .enqueue(content_a, v_a, pipe_a.clone(), idem_2)
            .expect("redelivered key duplicate coalesces");
        prop_assert!(dup_other_idem.is_duplicate());
        prop_assert_eq!(dup_other_idem.key(), &key_a);
        prop_assert_eq!(queue.job_count(), 1);

        // Reusing idem_1 for a distinct JobKey must fail with IdempotencyKeyConflict.
        let key_b = JobKey {
            content_id: content_b,
            source_version: v_b,
            pipeline: pipe_b.clone(),
        };
        if key_b != key_a {
            let err = queue
                .enqueue(content_b, v_b, pipe_b, idem_1)
                .expect_err("rebound idempotency key must fail");
            prop_assert_eq!(err, VectorJobError::IdempotencyKeyConflict(idem_1));
            prop_assert_eq!(queue.job_count(), 1);
            prop_assert_eq!(queue.phase(&key_b), None);
        }
    }

    #[test]
    fn differing_pipeline_identities_stay_isolated(
        content_id in arb_id32(),
        source_version in any::<u64>(),
        pipe_a in arb_pipeline(),
        pipe_b in arb_pipeline(),
        idem_a in arb_id32(),
        idem_b in arb_id32(),
        digest_a in arb_id32(),
        digest_b in arb_id32(),
    ) {
        prop_assume!(pipe_a != pipe_b);
        prop_assume!(idem_a != idem_b);

        let verifier = PrefixVerifier {
            expected_signer: "svc-embed".to_owned(),
            expected_sig_byte: 0xAB,
        };
        let mut queue = VectorJobQueue::new(2);
        let key_a = queue
            .enqueue(content_id, source_version, pipe_a.clone(), idem_a)
            .unwrap()
            .key()
            .clone();
        let key_b = queue
            .enqueue(content_id, source_version, pipe_b.clone(), idem_b)
            .unwrap()
            .key()
            .clone();

        queue.claim(&key_a).unwrap();
        queue.claim(&key_b).unwrap();

        let art_a = valid_artifact_for(&key_a, digest_a, "svc-embed", 0xAB);
        let art_b = valid_artifact_for(&key_b, digest_b, "svc-embed", 0xAB);

        let res_a = queue.complete(&key_a, &art_a, &verifier).unwrap();
        let res_b = queue.complete(&key_b, &art_b, &verifier).unwrap();
        prop_assert!(res_a.is_indexed());
        prop_assert!(res_b.is_indexed());
        prop_assert_eq!(queue.vector_count(), 2);
        prop_assert!(queue.has_vector(&content_id, &pipe_a));
        prop_assert!(queue.has_vector(&content_id, &pipe_b));
        prop_assert_eq!(
            queue.vector(&content_id, &pipe_a).unwrap().vector_digest,
            digest_a
        );
        prop_assert_eq!(
            queue.vector(&content_id, &pipe_b).unwrap().vector_digest,
            digest_b
        );
        let all = queue.vectors_for(&content_id);
        prop_assert_eq!(all.len(), 2);
        prop_assert!(all[0].pipeline < all[1].pipeline);
    }

    #[test]
    fn completion_gate_rejects_unsigned_invalid_and_mismatched_before_indexing(
        content_id in arb_id32(),
        other_content in arb_id32(),
        source_version in 0_u64..1000,
        pipe in arb_pipeline(),
        other_pipe in arb_pipeline(),
        idem in arb_id32(),
        digest in arb_id32(),
    ) {
        let verifier = PrefixVerifier {
            expected_signer: "svc-embed".to_owned(),
            expected_sig_byte: 0x77,
        };
        let mut queue = VectorJobQueue::new(2);
        let key = queue
            .enqueue(content_id, source_version, pipe, idem)
            .unwrap()
            .key()
            .clone();
        queue.claim(&key).unwrap();

        // 1. Unsigned artifact rejected; job stays Claimed and no vector stored.
        let mut unsigned = valid_artifact_for(&key, digest, "svc-embed", 0x77);
        unsigned.signature = None;
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &verifier),
            Err(VectorJobError::UnsignedArtifact)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // 2. Invalid signature rejected; job stays Claimed and no vector stored.
        let invalid_sig = valid_artifact_for(&key, digest, "svc-embed", 0x00);
        prop_assert_eq!(
            queue.complete(&key, &invalid_sig, &verifier),
            Err(VectorJobError::InvalidSignature)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // 3. Source-version lineage mismatch rejected.
        let mut wrong_ver = valid_artifact_for(&key, digest, "svc-embed", 0x77);
        wrong_ver.source_version = source_version.wrapping_add(1);
        prop_assert_eq!(
            queue.complete(&key, &wrong_ver, &verifier),
            Err(VectorJobError::LineageMismatch { key: key.clone() })
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // 4. Content or pipeline mismatch rejected.
        if other_content != content_id {
            let mut wrong_cid = valid_artifact_for(&key, digest, "svc-embed", 0x77);
            wrong_cid.content_id = other_content;
            prop_assert_eq!(
                queue.complete(&key, &wrong_cid, &verifier),
                Err(VectorJobError::LineageMismatch { key: key.clone() })
            );
        }
        if other_pipe != key.pipeline {
            let mut wrong_pipe = valid_artifact_for(&key, digest, "svc-embed", 0x77);
            wrong_pipe.pipeline = other_pipe;
            prop_assert_eq!(
                queue.complete(&key, &wrong_pipe, &verifier),
                Err(VectorJobError::LineageMismatch { key: key.clone() })
            );
        }

        // 5. Valid artifact still completes the claimed job and redelivery reports AlreadyIndexed.
        let valid = valid_artifact_for(&key, digest, "svc-embed", 0x77);
        let first = queue.complete(&key, &valid, &verifier).unwrap();
        prop_assert!(first.is_indexed());
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Indexed));
        prop_assert_eq!(queue.vector_count(), 1);

        let second = queue.complete(&key, &valid, &verifier).unwrap();
        prop_assert!(second.is_already_indexed());
        prop_assert_eq!(second.record(), first.record());
        prop_assert_eq!(queue.vector_count(), 1);
    }

    #[test]
    fn retry_budget_exhaustion_transitions_to_dead_lettered(
        content_id in arb_id32(),
        source_version in any::<u64>(),
        pipe in arb_pipeline(),
        idem in arb_id32(),
        max_attempts in 1_u32..8,
    ) {
        let mut queue = VectorJobQueue::new(max_attempts);
        let key = queue
            .enqueue(content_id, source_version, pipe, idem)
            .unwrap()
            .key()
            .clone();

        for attempt in 1..=max_attempts {
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Queued));
            prop_assert_eq!(
                queue.remaining_attempts(&key),
                Some(max_attempts - (attempt - 1))
            );
            queue.claim(&key).unwrap();
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            prop_assert!(queue.phase(&key).unwrap().is_in_flight());

            let next_phase = queue.fail(&key).unwrap();
            if attempt < max_attempts {
                prop_assert_eq!(next_phase, JobPhase::Queued);
                prop_assert!(!next_phase.is_terminal());
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
                prop_assert!(next_phase.is_terminal());
            }
        }

        prop_assert_eq!(queue.remaining_attempts(&key), Some(0));
        prop_assert_eq!(queue.dead_lettered(), vec![&key]);
        prop_assert_eq!(
            queue.claim(&key),
            Err(VectorJobError::WrongPhase {
                key,
                phase: JobPhase::DeadLettered,
            })
        );
    }

    #[test]
    fn randomized_operations_preserve_phase_accounting_invariants(
        max_attempts in 1_u32..5,
        ops in prop::collection::vec(arb_op(), 1..60),
    ) {
        let contents: [ContentId; 3] = [[1_u8; 32], [2_u8; 32], [3_u8; 32]];
        let pipes = [
            PipelineIdentity {
                provider: "p1".to_owned(),
                model: "m1".to_owned(),
                model_revision: "r1".to_owned(),
                preprocess_revision: "c1".to_owned(),
            },
            PipelineIdentity {
                provider: "p1".to_owned(),
                model: "m1".to_owned(),
                model_revision: "r2".to_owned(),
                preprocess_revision: "c1".to_owned(),
            },
            PipelineIdentity {
                provider: "p2".to_owned(),
                model: "m2".to_owned(),
                model_revision: "r1".to_owned(),
                preprocess_revision: "c2".to_owned(),
            },
        ];
        let verifier = PrefixVerifier {
            expected_signer: "svc".to_owned(),
            expected_sig_byte: 0x42,
        };
        let mut queue = VectorJobQueue::new(max_attempts);
        let mut seen_keys: Vec<JobKey> = Vec::new();

        for op in ops {
            match op {
                Op::Enqueue {
                    content_idx,
                    version,
                    pipe_idx,
                    idem_seed,
                } => {
                    let idem: IdempotencyKey = [idem_seed; 32];
                    if let Ok(outcome) =
                        queue.enqueue(contents[content_idx], version, pipes[pipe_idx].clone(), idem)
                    {
                        if let EnqueueOutcome::Queued(k) = outcome {
                            seen_keys.push(k);
                        }
                    }
                }
                Op::Claim { idx } if !seen_keys.is_empty() => {
                    let key = &seen_keys[idx % seen_keys.len()];
                    let _ = queue.claim(key);
                }
                Op::Fail { idx } if !seen_keys.is_empty() => {
                    let key = &seen_keys[idx % seen_keys.len()];
                    let _ = queue.fail(key);
                }
                Op::CompleteValid { idx, digest_byte } if !seen_keys.is_empty() => {
                    let key = &seen_keys[idx % seen_keys.len()];
                    let art = valid_artifact_for(key, [digest_byte; 32], "svc", 0x42);
                    let _ = queue.complete(key, &art, &verifier);
                }
                Op::CompleteUnsigned { idx } if !seen_keys.is_empty() => {
                    let key = &seen_keys[idx % seen_keys.len()];
                    let mut art = valid_artifact_for(key, [0x99; 32], "svc", 0x42);
                    art.signature = None;
                    let res = queue.complete(key, &art, &verifier);
                    if queue.phase(key) == Some(JobPhase::Claimed) {
                        prop_assert_eq!(res, Err(VectorJobError::UnsignedArtifact));
                    }
                }
                Op::CompleteInvalidSig { idx } if !seen_keys.is_empty() => {
                    let key = &seen_keys[idx % seen_keys.len()];
                    let art = valid_artifact_for(key, [0x99; 32], "svc", 0x00);
                    let res = queue.complete(key, &art, &verifier);
                    if queue.phase(key) == Some(JobPhase::Claimed) {
                        prop_assert_eq!(res, Err(VectorJobError::InvalidSignature));
                    }
                }
                _ => {}
            }

            let q = queue.count_in_phase(JobPhase::Queued);
            let c = queue.count_in_phase(JobPhase::Claimed);
            let i = queue.count_in_phase(JobPhase::Indexed);
            let d = queue.count_in_phase(JobPhase::DeadLettered);
            prop_assert_eq!(q + c + i + d, queue.job_count());
            prop_assert_eq!(queue.queued_jobs().len(), q);
            prop_assert_eq!(queue.claimed_jobs().len(), c);
            prop_assert_eq!(queue.dead_lettered().len(), d);
            prop_assert!(queue.vector_count() <= i);
            prop_assert_eq!(queue.is_empty(), queue.job_count() == 0 && queue.vector_count() == 0);
        }
    }
}
