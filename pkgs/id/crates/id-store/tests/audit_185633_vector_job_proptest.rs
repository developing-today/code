//! Property-based audit tests for `id_store::vector_job` (run 185633).
//!
//! Covers attempt-budget clamping and dead-lettering, idempotency key
//! coalescing vs. conflict detection, full four-field `PipelineIdentity`
//! isolation, pre-indexing signature/lineage rejection, completion
//! idempotency with source-version replacement, and phase accounting
//! invariants.

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, ContentId, DerivedArtifact, EnqueueOutcome,
    IdempotencyKey, IndexOutcome, JobKey, JobPhase, PipelineIdentity, VectorJobError,
    VectorJobQueue,
};
use proptest::prelude::*;

struct MatchDigestVerifier {
    expected_signer: String,
}

impl ArtifactVerifier for MatchDigestVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        artifact.signature.as_ref().is_some_and(|sig| {
            sig.signer == self.expected_signer && sig.signature == artifact.vector_digest
        })
    }
}

struct RejectAllVerifier;

impl ArtifactVerifier for RejectAllVerifier {
    fn verify(&self, _artifact: &DerivedArtifact) -> bool {
        false
    }
}

fn pipeline_strategy() -> impl Strategy<Value = PipelineIdentity> {
    (
        prop_oneof![Just("snowflake"), Just("bge"), Just("openai")],
        prop_oneof![Just("arctic-m"), Just("e5-large")],
        prop_oneof![Just("v1.0"), Just("v2.0"), Just("v2.1")],
        prop_oneof![Just("norm-a"), Just("norm-b")],
    )
        .prop_map(|(provider, model, model_revision, preprocess_revision)| {
            PipelineIdentity {
                provider: provider.to_owned(),
                model: model.to_owned(),
                model_revision: model_revision.to_owned(),
                preprocess_revision: preprocess_revision.to_owned(),
            }
        })
}

fn id32(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn signed_artifact(
    key: &JobKey,
    vector_digest: [u8; 32],
    signer: &str,
) -> DerivedArtifact {
    DerivedArtifact {
        content_id: key.content_id,
        source_version: key.source_version,
        pipeline: key.pipeline.clone(),
        vector_digest,
        signature: Some(ArtifactSignature {
            signer: signer.to_owned(),
            signature: vector_digest,
        }),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn max_attempts_zero_clamped_and_retry_dead_letter_budget(
        raw_max in 0u32..=6,
        content_byte in any::<u8>(),
        version in 0u64..=100,
        pipeline in pipeline_strategy(),
        idem_byte in any::<u8>(),
    ) {
        let mut queue = VectorJobQueue::new(raw_max);
        let effective_max = raw_max.max(1);
        prop_assert_eq!(queue.max_attempts(), effective_max);
        prop_assert!(queue.is_empty());

        let outcome = queue.enqueue(
            id32(content_byte),
            version,
            pipeline,
            id32(idem_byte),
        );
        let Ok(EnqueueOutcome::Queued(key)) = outcome else {
            return Err(TestCaseError::fail("fresh enqueue must return Queued"));
        };
        prop_assert!(EnqueueOutcome::Queued(key.clone()).is_queued());
        prop_assert!(!EnqueueOutcome::Queued(key.clone()).is_duplicate());
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Queued));
        prop_assert_eq!(queue.attempts(&key), Some(0));
        prop_assert_eq!(queue.remaining_attempts(&key), Some(effective_max));
        prop_assert_eq!(JobPhase::Queued.as_str(), "queued");
        prop_assert!(!JobPhase::Queued.is_terminal());
        prop_assert!(!JobPhase::Queued.is_in_flight());

        for attempt in 1..=effective_max {
            prop_assert_eq!(queue.claim(&key), Ok(()));
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
            prop_assert!(JobPhase::Claimed.is_in_flight());
            prop_assert!(!JobPhase::Claimed.is_terminal());
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            prop_assert_eq!(queue.remaining_attempts(&key), Some(effective_max - attempt));

            let expected_phase = if attempt >= effective_max {
                JobPhase::DeadLettered
            } else {
                JobPhase::Queued
            };
            prop_assert_eq!(queue.fail(&key), Ok(expected_phase));
            prop_assert_eq!(queue.phase(&key), Some(expected_phase));
        }

        prop_assert!(JobPhase::DeadLettered.is_terminal());
        prop_assert_eq!(JobPhase::DeadLettered.as_str(), "dead_lettered");
        prop_assert_eq!(queue.dead_lettered(), vec![&key]);
        prop_assert_eq!(
            queue.claim(&key),
            Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase: JobPhase::DeadLettered,
            })
        );
        prop_assert_eq!(
            queue.fail(&key),
            Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase: JobPhase::DeadLettered,
            })
        );
        let verifier = MatchDigestVerifier {
            expected_signer: "svc".to_owned(),
        };
        let artifact = signed_artifact(&key, id32(9), "svc");
        prop_assert_eq!(
            queue.complete(&key, &artifact, &verifier),
            Err(VectorJobError::WrongPhase {
                key,
                phase: JobPhase::DeadLettered,
            })
        );
    }

    #[test]
    fn enqueue_idempotency_coalescing_and_key_conflict(
        content_a in any::<u8>(),
        content_delta in 1u8..=200,
        version in 0u64..=50,
        pipeline in pipeline_strategy(),
        idem_a in any::<u8>(),
        idem_delta in 1u8..=200,
    ) {
        let mut queue = VectorJobQueue::new(3);
        let cid_a: ContentId = id32(content_a);
        let cid_b: ContentId = id32(content_a.wrapping_add(content_delta));
        let key_a: IdempotencyKey = id32(idem_a);
        let key_b: IdempotencyKey = id32(idem_a.wrapping_add(idem_delta));

        let first = queue.enqueue(cid_a, version, pipeline.clone(), key_a);
        let Ok(EnqueueOutcome::Queued(job_key)) = first else {
            return Err(TestCaseError::fail("initial enqueue must succeed"));
        };

        // Same job, same idempotency key -> Duplicate.
        let dup_same = queue.enqueue(cid_a, version, pipeline.clone(), key_a);
        let Ok(dup_same) = dup_same else {
            return Err(TestCaseError::fail("duplicate with same key must succeed"));
        };
        prop_assert!(dup_same.is_duplicate());
        prop_assert_eq!(dup_same.key(), &job_key);

        // Same job, fresh idempotency key -> Duplicate, no new job.
        let dup_other = queue.enqueue(cid_a, version, pipeline.clone(), key_b);
        let Ok(dup_other) = dup_other else {
            return Err(TestCaseError::fail("duplicate with new key must succeed"));
        };
        prop_assert!(dup_other.is_duplicate());
        prop_assert_eq!(dup_other.key(), &job_key);
        prop_assert_eq!(queue.job_count(), 1);

        // Bound idempotency key reused for a different content_id -> IdempotencyKeyConflict.
        let conflict = queue.enqueue(cid_b, version, pipeline, key_a);
        prop_assert_eq!(conflict, Err(VectorJobError::IdempotencyKeyConflict(key_a)));
        prop_assert_eq!(queue.job_count(), 1);
    }

    #[test]
    fn pipeline_identity_isolation_across_all_four_fields(
        content_byte in any::<u8>(),
        version in 0u64..=50,
        field_idx in 0u8..4,
        base_pipeline in pipeline_strategy(),
        digest_a in any::<u8>(),
        digest_b in any::<u8>(),
    ) {
        let mut alt_pipeline = base_pipeline.clone();
        match field_idx {
            0 => alt_pipeline.provider.push_str("-alt"),
            1 => alt_pipeline.model.push_str("-alt"),
            2 => alt_pipeline.model_revision.push_str("-alt"),
            _ => alt_pipeline.preprocess_revision.push_str("-alt"),
        }

        let mut queue = VectorJobQueue::new(2);
        let cid = id32(content_byte);
        let verifier = MatchDigestVerifier {
            expected_signer: "embed-svc".to_owned(),
        };

        let Ok(EnqueueOutcome::Queued(k1)) = queue.enqueue(cid, version, base_pipeline.clone(), id32(1)) else {
            return Err(TestCaseError::fail("first pipeline enqueue failed"));
        };
        let Ok(EnqueueOutcome::Queued(k2)) = queue.enqueue(cid, version, alt_pipeline.clone(), id32(2)) else {
            return Err(TestCaseError::fail("second pipeline enqueue failed"));
        };
        prop_assert_ne!(&k1, &k2);

        prop_assert_eq!(queue.claim(&k1), Ok(()));
        prop_assert_eq!(queue.claim(&k2), Ok(()));
        let art1 = signed_artifact(&k1, id32(digest_a), "embed-svc");
        let art2 = signed_artifact(&k2, id32(digest_b), "embed-svc");
        prop_assert!(queue.complete(&k1, &art1, &verifier).is_ok());
        prop_assert!(queue.complete(&k2, &art2, &verifier).is_ok());

        prop_assert_eq!(queue.vector_count(), 2);
        prop_assert_eq!(queue.vectors_for(&cid).len(), 2);
        prop_assert!(queue.has_vector(&cid, &base_pipeline));
        prop_assert!(queue.has_vector(&cid, &alt_pipeline));
        prop_assert_eq!(
            queue.vector(&cid, &base_pipeline).map(|r| r.vector_digest),
            Some(id32(digest_a))
        );
        prop_assert_eq!(
            queue.vector(&cid, &alt_pipeline).map(|r| r.vector_digest),
            Some(id32(digest_b))
        );
    }

    #[test]
    fn unsigned_invalid_and_lineage_mismatch_rejected_before_indexing(
        content_byte in any::<u8>(),
        version in 0u64..=100,
        pipeline in pipeline_strategy(),
        digest_byte in any::<u8>(),
    ) {
        let mut queue = VectorJobQueue::new(2);
        let cid = id32(content_byte);
        let Ok(EnqueueOutcome::Queued(key)) = queue.enqueue(cid, version, pipeline.clone(), id32(1)) else {
            return Err(TestCaseError::fail("enqueue failed"));
        };
        prop_assert_eq!(queue.claim(&key), Ok(()));

        let verifier = MatchDigestVerifier {
            expected_signer: "embed-svc".to_owned(),
        };

        // 1. Lineage mismatch on source_version.
        let mut wrong_lineage = signed_artifact(&key, id32(digest_byte), "embed-svc");
        wrong_lineage.source_version = version.wrapping_add(1);
        prop_assert_eq!(
            queue.complete(&key, &wrong_lineage, &verifier),
            Err(VectorJobError::LineageMismatch { key: key.clone() })
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // 2. Unsigned artifact rejected before indexing.
        let mut unsigned = signed_artifact(&key, id32(digest_byte), "embed-svc");
        unsigned.signature = None;
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &verifier),
            Err(VectorJobError::UnsignedArtifact)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // 3. Invalid signature rejected before indexing.
        let signed = signed_artifact(&key, id32(digest_byte), "embed-svc");
        prop_assert_eq!(
            queue.complete(&key, &signed, &RejectAllVerifier),
            Err(VectorJobError::InvalidSignature)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // 4. Corrected signed artifact completes the still-claimed job.
        let completed = queue.complete(&key, &signed, &verifier);
        let Ok(outcome) = completed else {
            return Err(TestCaseError::fail("valid artifact must complete claimed job"));
        };
        prop_assert!(outcome.is_indexed());
        prop_assert!(!outcome.is_already_indexed());
        prop_assert_eq!(outcome.record().vector_digest, id32(digest_byte));
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Indexed));
        prop_assert_eq!(queue.vector_count(), 1);
    }

    #[test]
    fn completion_idempotency_and_newer_source_version_replacement(
        content_byte in any::<u8>(),
        v1 in 0u64..=1000,
        v_delta in 1u64..=100,
        pipeline in pipeline_strategy(),
        digest_1 in any::<u8>(),
        digest_2 in any::<u8>(),
    ) {
        let v2 = v1.saturating_add(v_delta);
        let mut queue = VectorJobQueue::new(2);
        let cid = id32(content_byte);
        let verifier = MatchDigestVerifier {
            expected_signer: "embed-svc".to_owned(),
        };

        let Ok(EnqueueOutcome::Queued(k1)) = queue.enqueue(cid, v1, pipeline.clone(), id32(10)) else {
            return Err(TestCaseError::fail("v1 enqueue failed"));
        };
        prop_assert_eq!(queue.claim(&k1), Ok(()));
        let art1 = signed_artifact(&k1, id32(digest_1), "embed-svc");
        let Ok(first_complete) = queue.complete(&k1, &art1, &verifier) else {
            return Err(TestCaseError::fail("v1 complete failed"));
        };
        prop_assert!(first_complete.is_indexed());

        // Redelivered completion on already-indexed job -> AlreadyIndexed.
        let Ok(repeat_complete) = queue.complete(&k1, &art1, &verifier) else {
            return Err(TestCaseError::fail("repeat complete must return AlreadyIndexed"));
        };
        prop_assert!(repeat_complete.is_already_indexed());
        prop_assert_eq!(repeat_complete, IndexOutcome::AlreadyIndexed(first_complete.record().clone()));
        prop_assert_eq!(queue.vector_count(), 1);

        // Newer source version for same (content_id, pipeline) replaces stored vector in place.
        let Ok(EnqueueOutcome::Queued(k2)) = queue.enqueue(cid, v2, pipeline.clone(), id32(20)) else {
            return Err(TestCaseError::fail("v2 enqueue failed"));
        };
        prop_assert_eq!(queue.claim(&k2), Ok(()));
        let art2 = signed_artifact(&k2, id32(digest_2), "embed-svc");
        let Ok(v2_complete) = queue.complete(&k2, &art2, &verifier) else {
            return Err(TestCaseError::fail("v2 complete failed"));
        };
        prop_assert!(v2_complete.is_indexed());
        prop_assert_eq!(queue.job_count(), 2);
        prop_assert_eq!(queue.vector_count(), 1);
        let Some(stored) = queue.vector(&cid, &pipeline) else {
            return Err(TestCaseError::fail("stored vector missing"));
        };
        prop_assert_eq!(stored.source_version, v2);
        prop_assert_eq!(stored.vector_digest, id32(digest_2));
    }

    #[test]
    fn phase_counts_and_job_listings_partition_total_jobs(
        max_attempts in 1u32..=3,
        ops in prop::collection::vec((0u8..4, 0u8..4, 0u8..2), 1..=24),
    ) {
        let mut queue = VectorJobQueue::new(max_attempts);
        let verifier = MatchDigestVerifier {
            expected_signer: "embed-svc".to_owned(),
        };
        let mut keys: Vec<JobKey> = Vec::new();

        for (step, (op_kind, slot, digest_seed)) in ops.into_iter().enumerate() {
            let pipeline = PipelineIdentity {
                provider: "snowflake".to_owned(),
                model: "arctic-m".to_owned(),
                model_revision: format!("v{}", slot % 2),
                preprocess_revision: "norm-a".to_owned(),
            };
            match op_kind {
                0 => {
                    let idem = id32(u8::try_from(step % 250).unwrap_or(0));
                    if let Ok(EnqueueOutcome::Queued(k)) =
                        queue.enqueue(id32(slot), u64::from(digest_seed), pipeline, idem)
                    {
                        keys.push(k);
                    }
                }
                1 => {
                    if let Some(k) = keys.get(usize::from(slot) % keys.len().max(1)) {
                        let _ = queue.claim(k);
                    }
                }
                2 => {
                    if let Some(k) = keys.get(usize::from(slot) % keys.len().max(1)) {
                        let _ = queue.fail(k);
                    }
                }
                _ => {
                    if let Some(k) = keys.get(usize::from(slot) % keys.len().max(1)) {
                        let art = signed_artifact(k, id32(digest_seed), "embed-svc");
                        let _ = queue.complete(k, &art, &verifier);
                    }
                }
            }

            let queued = queue.count_in_phase(JobPhase::Queued);
            let claimed = queue.count_in_phase(JobPhase::Claimed);
            let indexed = queue.count_in_phase(JobPhase::Indexed);
            let dlq = queue.count_in_phase(JobPhase::DeadLettered);
            prop_assert_eq!(queued + claimed + indexed + dlq, queue.job_count());
            prop_assert_eq!(queue.queued_jobs().len(), queued);
            prop_assert_eq!(queue.claimed_jobs().len(), claimed);
            prop_assert_eq!(queue.dead_lettered().len(), dlq);
            prop_assert_eq!(
                queue.is_empty(),
                queue.job_count() == 0 && queue.vector_count() == 0
            );
        }
    }
}
