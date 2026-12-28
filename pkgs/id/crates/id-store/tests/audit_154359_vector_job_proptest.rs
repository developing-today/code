#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::vector_job`]:
//! idempotent enqueue coalescing, idempotency-key conflict detection,
//! attempt-budget / dead-letter transitions, pipeline-space isolation,
//! and derived-artifact lineage + signature gating before indexing.
//!
//! Producer batch `154359` (Refs #9084, #9113, #9138, #10171, #4405, #20785).

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, EnqueueOutcome, IndexOutcome, JobKey,
    JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

struct PrefixVerifier {
    expected_signer: String,
    expected_byte: u8,
}

impl ArtifactVerifier for PrefixVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        artifact.signature.as_ref().is_some_and(|sig| {
            sig.signer == self.expected_signer && sig.signature[0] == self.expected_byte
        })
    }
}

fn pipeline(rev: u8, prep: u8) -> PipelineIdentity {
    PipelineIdentity {
        provider: "snowflake".to_owned(),
        model: "arctic-embed-m".to_owned(),
        model_revision: format!("v{rev}"),
        preprocess_revision: format!("p{prep}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn zero_max_attempts_clamps_to_one_and_dlq_triggers_after_budget(
        max_attempts in 0_u32..8_u32,
        content_seed in any::<u8>(),
        source_version in 1_u64..1_000_u64,
        key_seed in any::<u8>(),
    ) {
        let mut queue = VectorJobQueue::new(max_attempts);
        let effective_budget = max_attempts.max(1);
        prop_assert_eq!(queue.max_attempts(), effective_budget);
        prop_assert!(queue.is_empty());

        let outcome = queue
            .enqueue(
                [content_seed; 32],
                source_version,
                pipeline(1, 1),
                [key_seed; 32],
            )
            .unwrap();
        prop_assert!(outcome.is_queued());
        let job_key = outcome.key().clone();
        prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::Queued));
        prop_assert_eq!(queue.attempts(&job_key), Some(0));
        prop_assert_eq!(queue.remaining_attempts(&job_key), Some(effective_budget));

        for attempt in 1..=effective_budget {
            queue.claim(&job_key).unwrap();
            prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&job_key), Some(attempt));
            prop_assert_eq!(
                queue.remaining_attempts(&job_key),
                Some(effective_budget - attempt)
            );

            let next_phase = queue.fail(&job_key).unwrap();
            if attempt < effective_budget {
                prop_assert_eq!(next_phase, JobPhase::Queued);
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
            }
        }

        prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::DeadLettered));
        prop_assert_eq!(queue.dead_lettered(), vec![&job_key]);
        // Claiming a dead-lettered job fails with WrongPhase.
        prop_assert_eq!(
            queue.claim(&job_key).unwrap_err(),
            VectorJobError::WrongPhase {
                key: job_key,
                phase: JobPhase::DeadLettered,
            }
        );
    }

    #[test]
    fn enqueue_coalesces_duplicates_and_rejects_key_rebinding(
        content_a in 1_u8..120_u8,
        content_b in 121_u8..250_u8,
        version in 1_u64..100_u64,
        idem_a in 1_u8..120_u8,
        idem_b in 121_u8..250_u8,
    ) {
        let mut queue = VectorJobQueue::new(3);
        let pipe = pipeline(1, 1);

        let first = queue
            .enqueue([content_a; 32], version, pipe.clone(), [idem_a; 32])
            .unwrap();
        prop_assert!(matches!(first, EnqueueOutcome::Queued(_)));

        // Redelivery with same idempotency key coalesces.
        let dup_same_key = queue
            .enqueue([content_a; 32], version, pipe.clone(), [idem_a; 32])
            .unwrap();
        prop_assert!(dup_same_key.is_duplicate());

        // Redelivery with different idempotency key for same job coalesces too.
        let dup_other_key = queue
            .enqueue([content_a; 32], version, pipe.clone(), [idem_b; 32])
            .unwrap();
        prop_assert!(dup_other_key.is_duplicate());
        prop_assert_eq!(queue.job_count(), 1);

        // Reusing idem_a for a different content must reject with IdempotencyKeyConflict.
        let conflict = queue
            .enqueue([content_b; 32], version, pipe, [idem_a; 32])
            .unwrap_err();
        prop_assert_eq!(conflict, VectorJobError::IdempotencyKeyConflict([idem_a; 32]));
        prop_assert_eq!(queue.job_count(), 1);
    }

    #[test]
    fn unsigned_and_invalid_artifacts_never_index_and_leave_job_claimed(
        content_seed in any::<u8>(),
        version in 1_u64..500_u64,
        digest_seed in any::<u8>(),
    ) {
        let mut queue = VectorJobQueue::new(2);
        let pipe = pipeline(2, 1);
        let content_id = [content_seed; 32];
        let key = queue
            .enqueue(content_id, version, pipe.clone(), [content_seed.wrapping_add(7); 32])
            .unwrap()
            .key()
            .clone();
        queue.claim(&key).unwrap();

        let verifier = PrefixVerifier {
            expected_signer: "embed-svc".to_owned(),
            expected_byte: 0xAA,
        };

        // 1. Unsigned artifact rejected before indexing.
        let unsigned = DerivedArtifact {
            content_id,
            source_version: version,
            pipeline: pipe.clone(),
            vector_digest: [digest_seed; 32],
            signature: None,
        };
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &verifier).unwrap_err(),
            VectorJobError::UnsignedArtifact
        );
        prop_assert_eq!(queue.vector_count(), 0);
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));

        // 2. Invalid signature rejected before indexing.
        let bad_sig = DerivedArtifact {
            signature: Some(ArtifactSignature {
                signer: "embed-svc".to_owned(),
                signature: [0x55; 32],
            }),
            ..unsigned.clone()
        };
        prop_assert_eq!(
            queue.complete(&key, &bad_sig, &verifier).unwrap_err(),
            VectorJobError::InvalidSignature
        );
        prop_assert_eq!(queue.vector_count(), 0);
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));

        // 3. Lineage mismatch rejected before indexing.
        let wrong_version = DerivedArtifact {
            source_version: version.wrapping_add(1),
            signature: Some(ArtifactSignature {
                signer: "embed-svc".to_owned(),
                signature: [0xAA; 32],
            }),
            ..unsigned.clone()
        };
        prop_assert_eq!(
            queue.complete(&key, &wrong_version, &verifier).unwrap_err(),
            VectorJobError::LineageMismatch { key: key.clone() }
        );
        prop_assert_eq!(queue.vector_count(), 0);

        // 4. Valid artifact completes the job and idempotently returns AlreadyIndexed on retry.
        let valid = DerivedArtifact {
            signature: Some(ArtifactSignature {
                signer: "embed-svc".to_owned(),
                signature: [0xAA; 32],
            }),
            ..unsigned
        };
        let indexed = queue.complete(&key, &valid, &verifier).unwrap();
        prop_assert!(indexed.is_indexed());
        prop_assert_eq!(queue.vector_count(), 1);
        prop_assert!(queue.has_vector(&content_id, &pipe));

        let replay = queue.complete(&key, &valid, &verifier).unwrap();
        prop_assert!(matches!(replay, IndexOutcome::AlreadyIndexed(_)));
        prop_assert_eq!(queue.vector_count(), 1);
    }

    #[test]
    fn distinct_model_revisions_remain_isolated_vector_spaces(
        content_seed in any::<u8>(),
        revs in prop::collection::btree_set(1_u8..16_u8, 2..6),
    ) {
        let mut queue = VectorJobQueue::new(2);
        let content_id = [content_seed; 32];
        let verifier = PrefixVerifier {
            expected_signer: "embed-svc".to_owned(),
            expected_byte: 0x01,
        };

        for &rev in &revs {
            let pipe = pipeline(rev, 1);
            let key: JobKey = queue
                .enqueue(content_id, 1, pipe.clone(), [rev; 32])
                .unwrap()
                .key()
                .clone();
            queue.claim(&key).unwrap();
            let artifact = DerivedArtifact {
                content_id,
                source_version: 1,
                pipeline: pipe,
                vector_digest: [rev.wrapping_mul(3); 32],
                signature: Some(ArtifactSignature {
                    signer: "embed-svc".to_owned(),
                    signature: [0x01; 32],
                }),
            };
            queue.complete(&key, &artifact, &verifier).unwrap();
        }

        prop_assert_eq!(queue.vector_count(), revs.len());
        prop_assert_eq!(queue.vectors_for(&content_id).len(), revs.len());
    }
}
