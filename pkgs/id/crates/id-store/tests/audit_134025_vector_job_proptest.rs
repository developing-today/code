#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::vector_job` (audit batch 2026-12-26T13:40:25Z).
//!
//! Covers:
//! - Attempt-budget floor (`max_attempts == 0` -> `1`) and dead-letter transition bounds
//! - Enqueue idempotency and idempotency-key conflict rejection
//! - Pre-indexing lineage and signature gates (`LineageMismatch`, `UnsignedArtifact`, `InvalidSignature`)
//! - Full pipeline-identity isolation and single-vector-per-identity replacement on newer source versions

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, EnqueueOutcome, IndexOutcome, JobPhase,
    PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

struct FixedVerifier(bool);

impl ArtifactVerifier for FixedVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        self.0 && artifact.signature.is_some()
    }
}

fn pipeline_strategy() -> impl Strategy<Value = PipelineIdentity> {
    (
        "[a-z]{2,8}",
        "[a-z0-9-]{2,12}",
        "[a-z0-9.]{1,8}",
        "[a-z0-9.]{1,8}",
    )
        .prop_map(|(provider, model, model_revision, preprocess_revision)| {
            PipelineIdentity {
                provider,
                model,
                model_revision,
                preprocess_revision,
            }
        })
}

proptest! {
    #[test]
    fn attempt_budget_floors_at_one_and_dead_letters_on_exhaustion(
        raw_budget in 0u32..=8u32,
        content_id in any::<[u8; 32]>(),
        source_version in any::<u64>(),
        pipeline in pipeline_strategy(),
        idem_key in any::<[u8; 32]>(),
    ) {
        let mut queue = VectorJobQueue::new(raw_budget);
        let effective = raw_budget.max(1);
        prop_assert_eq!(queue.max_attempts(), effective);
        prop_assert!(queue.is_empty());

        let outcome = queue
            .enqueue(content_id, source_version, pipeline, idem_key)
            .unwrap();
        prop_assert!(outcome.is_queued());
        let key = outcome.key().clone();
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Queued));
        prop_assert_eq!(queue.remaining_attempts(&key), Some(effective));

        for attempt in 1..=effective {
            queue.claim(&key).unwrap();
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            prop_assert_eq!(queue.remaining_attempts(&key), Some(effective - attempt));

            let next_phase = queue.fail(&key).unwrap();
            if attempt < effective {
                prop_assert_eq!(next_phase, JobPhase::Queued);
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
                prop_assert!(next_phase.is_terminal());
            }
        }

        prop_assert_eq!(queue.dead_lettered(), vec![&key]);
        let matched = matches!(
            queue.claim(&key),
            Err(VectorJobError::WrongPhase {
                phase: JobPhase::DeadLettered,
                ..
            })
        );
        prop_assert!(matched);
    }

    #[test]
    fn enqueue_is_idempotent_and_rejects_key_rebinding(
        content_a in any::<[u8; 32]>(),
        content_b in any::<[u8; 32]>(),
        version in any::<u64>(),
        pipeline in pipeline_strategy(),
        idem_a in any::<[u8; 32]>(),
        idem_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(content_a != content_b && idem_a != idem_b);

        let mut queue = VectorJobQueue::new(3);
        let first = queue
            .enqueue(content_a, version, pipeline.clone(), idem_a)
            .unwrap();
        prop_assert!(first.is_queued());

        let dup_same_key = queue
            .enqueue(content_a, version, pipeline.clone(), idem_a)
            .unwrap();
        prop_assert!(dup_same_key.is_duplicate());
        prop_assert_eq!(dup_same_key.key(), first.key());

        let dup_new_key = queue
            .enqueue(content_a, version, pipeline.clone(), idem_b)
            .unwrap();
        prop_assert!(matches!(dup_new_key, EnqueueOutcome::Duplicate(_)));
        prop_assert_eq!(queue.job_count(), 1);

        let conflict = queue.enqueue(content_b, version, pipeline, idem_a);
        prop_assert_eq!(conflict, Err(VectorJobError::IdempotencyKeyConflict(idem_a)));
        prop_assert_eq!(queue.job_count(), 1);
    }

    #[test]
    fn signature_and_lineage_gates_reject_before_indexing_and_preserve_claim(
        content_id in any::<[u8; 32]>(),
        source_version in 0u64..100_000u64,
        pipeline in pipeline_strategy(),
        idem_key in any::<[u8; 32]>(),
        vector_digest in any::<[u8; 32]>(),
        sig_bytes in any::<[u8; 32]>(),
    ) {
        let mut queue = VectorJobQueue::new(2);
        let key = queue
            .enqueue(content_id, source_version, pipeline.clone(), idem_key)
            .unwrap()
            .key()
            .clone();
        queue.claim(&key).unwrap();

        let accept = FixedVerifier(true);
        let reject = FixedVerifier(false);

        let bad_lineage = DerivedArtifact {
            content_id,
            source_version: source_version.wrapping_add(1),
            pipeline: pipeline.clone(),
            vector_digest,
            signature: Some(ArtifactSignature {
                signer: "embed-svc".to_owned(),
                signature: sig_bytes,
            }),
        };
        let matched = matches!(
            queue.complete(&key, &bad_lineage, &accept),
            Err(VectorJobError::LineageMismatch { .. })
        );
        prop_assert!(matched);
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        let unsigned = DerivedArtifact {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
            vector_digest,
            signature: None,
        };
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &accept),
            Err(VectorJobError::UnsignedArtifact)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        let signed = DerivedArtifact {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
            vector_digest,
            signature: Some(ArtifactSignature {
                signer: "embed-svc".to_owned(),
                signature: sig_bytes,
            }),
        };
        prop_assert_eq!(
            queue.complete(&key, &signed, &reject),
            Err(VectorJobError::InvalidSignature)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        let completed = queue.complete(&key, &signed, &accept).unwrap();
        prop_assert!(completed.is_indexed());
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Indexed));
        prop_assert_eq!(queue.vector_count(), 1);
        prop_assert!(queue.has_vector(&content_id, &pipeline));

        let replay = queue.complete(&key, &signed, &accept).unwrap();
        prop_assert!(matches!(replay, IndexOutcome::AlreadyIndexed(_)));
        prop_assert_eq!(queue.vector_count(), 1);
    }

    #[test]
    fn distinct_model_revisions_stay_isolated_while_newer_versions_replace_in_space(
        content_id in any::<[u8; 32]>(),
        v1 in 1u64..1000u64,
        delta in 1u64..1000u64,
        base_pipeline in pipeline_strategy(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        digest_c in any::<[u8; 32]>(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
    ) {
        prop_assume!(k1 != k2 && k1 != k3 && k2 != k3);
        let v2 = v1 + delta;
        let mut alt_pipeline = base_pipeline.clone();
        alt_pipeline.model_revision.push_str("-v2");

        let mut queue = VectorJobQueue::new(2);
        let accept = FixedVerifier(true);

        let job1 = queue
            .enqueue(content_id, v1, base_pipeline.clone(), k1)
            .unwrap()
            .key()
            .clone();
        queue.claim(&job1).unwrap();
        let art1 = DerivedArtifact {
            content_id,
            source_version: v1,
            pipeline: base_pipeline.clone(),
            vector_digest: digest_a,
            signature: Some(ArtifactSignature {
                signer: "svc".to_owned(),
                signature: [1u8; 32],
            }),
        };
        queue.complete(&job1, &art1, &accept).unwrap();

        let job2 = queue
            .enqueue(content_id, v1, alt_pipeline.clone(), k2)
            .unwrap()
            .key()
            .clone();
        queue.claim(&job2).unwrap();
        let art2 = DerivedArtifact {
            content_id,
            source_version: v1,
            pipeline: alt_pipeline.clone(),
            vector_digest: digest_b,
            signature: Some(ArtifactSignature {
                signer: "svc".to_owned(),
                signature: [2u8; 32],
            }),
        };
        queue.complete(&job2, &art2, &accept).unwrap();
        prop_assert_eq!(queue.vector_count(), 2);
        prop_assert_eq!(queue.vectors_for(&content_id).len(), 2);

        let job3 = queue
            .enqueue(content_id, v2, base_pipeline.clone(), k3)
            .unwrap()
            .key()
            .clone();
        queue.claim(&job3).unwrap();
        let art3 = DerivedArtifact {
            content_id,
            source_version: v2,
            pipeline: base_pipeline.clone(),
            vector_digest: digest_c,
            signature: Some(ArtifactSignature {
                signer: "svc".to_owned(),
                signature: [3u8; 32],
            }),
        };
        queue.complete(&job3, &art3, &accept).unwrap();

        prop_assert_eq!(queue.vector_count(), 2);
        let updated = queue.vector(&content_id, &base_pipeline).unwrap();
        prop_assert_eq!(updated.source_version, v2);
        prop_assert_eq!(updated.vector_digest, digest_c);
        let untouched = queue.vector(&content_id, &alt_pipeline).unwrap();
        prop_assert_eq!(untouched.source_version, v1);
        prop_assert_eq!(untouched.vector_digest, digest_b);
    }
}
