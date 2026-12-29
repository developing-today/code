#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, ContentId, DerivedArtifact, EnqueueOutcome,
    IdempotencyKey, IndexOutcome, JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

struct FixedVerifier {
    accept: bool,
}

impl ArtifactVerifier for FixedVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        self.accept && artifact.signature.is_some()
    }
}

fn pipeline_with(provider: u8, model: u8, model_rev: u8, preprocess_rev: u8) -> PipelineIdentity {
    PipelineIdentity {
        provider: format!("prov-{provider}"),
        model: format!("model-{model}"),
        model_revision: format!("mrev-{model_rev}"),
        preprocess_revision: format!("prep-{preprocess_rev}"),
    }
}

fn signed_artifact(
    content_id: ContentId,
    source_version: u64,
    pipeline: PipelineIdentity,
    vector_digest: [u8; 32],
    signed: bool,
) -> DerivedArtifact {
    DerivedArtifact {
        content_id,
        source_version,
        pipeline,
        vector_digest,
        signature: signed.then(|| ArtifactSignature {
            signer: "embedder-audit".to_owned(),
            signature: [0x5A; 32],
        }),
    }
}

proptest! {
    #[test]
    fn prop_duplicate_enqueue_coalesces_and_key_conflict_rejects(
        content_byte in any::<u8>(),
        source_version in 0u64..10_000,
        prov in 0u8..4,
        model in 0u8..4,
        mrev in 0u8..4,
        prep in 0u8..4,
        key_byte in any::<u8>(),
        redeliver_byte in any::<u8>(),
        conflict_dim in 0u8..6,
    ) {
        let mut queue = VectorJobQueue::new(3);
        let content_id: ContentId = [content_byte; 32];
        let pipeline = pipeline_with(prov, model, mrev, prep);
        let idem_key: IdempotencyKey = [key_byte; 32];
        let redeliver_key: IdempotencyKey = [redeliver_byte; 32];

        let first = queue
            .enqueue(content_id, source_version, pipeline.clone(), idem_key)
            .unwrap();
        prop_assert!(first.is_queued());
        prop_assert!(!first.is_duplicate());
        let job_key = first.key().clone();

        let dup_same = queue
            .enqueue(content_id, source_version, pipeline.clone(), idem_key)
            .unwrap();
        prop_assert_eq!(dup_same, EnqueueOutcome::Duplicate(job_key.clone()));

        let dup_redeliver = queue
            .enqueue(content_id, source_version, pipeline.clone(), redeliver_key)
            .unwrap();
        prop_assert_eq!(dup_redeliver, EnqueueOutcome::Duplicate(job_key));
        prop_assert_eq!(queue.job_count(), 1);

        let mut other_content = content_id;
        let mut other_version = source_version;
        let mut other_pipeline = pipeline;
        match conflict_dim {
            0 => other_content[0] = other_content[0].wrapping_add(1),
            1 => other_version = other_version.wrapping_add(1),
            2 => other_pipeline.provider.push_str("-alt"),
            3 => other_pipeline.model.push_str("-alt"),
            4 => other_pipeline.model_revision.push_str("-alt"),
            _ => other_pipeline.preprocess_revision.push_str("-alt"),
        }

        let err = queue
            .enqueue(other_content, other_version, other_pipeline, idem_key)
            .unwrap_err();
        prop_assert_eq!(err, VectorJobError::IdempotencyKeyConflict(idem_key));
        prop_assert_eq!(queue.job_count(), 1);
    }

    #[test]
    fn prop_attempt_budget_clamps_zero_and_dead_letters_at_exact_limit(
        raw_budget in 0u32..=6,
        content_byte in any::<u8>(),
        source_version in 0u64..1000,
    ) {
        let mut queue = VectorJobQueue::new(raw_budget);
        let effective = raw_budget.max(1);
        prop_assert_eq!(queue.max_attempts(), effective);

        let key = queue
            .enqueue(
                [content_byte; 32],
                source_version,
                pipeline_with(1, 1, 1, 1),
                [content_byte.wrapping_add(1); 32],
            )
            .unwrap()
            .key()
            .clone();

        for attempt in 1..=effective {
            queue.claim(&key).unwrap();
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            prop_assert_eq!(queue.remaining_attempts(&key), Some(effective - attempt));

            let next_phase = queue.fail(&key).unwrap();
            if attempt < effective {
                prop_assert_eq!(next_phase, JobPhase::Queued);
                prop_assert!(!next_phase.is_terminal());
                prop_assert!(!next_phase.is_in_flight());
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
                prop_assert!(next_phase.is_terminal());
                prop_assert_eq!(next_phase.as_str(), "dead_lettered");
                prop_assert_eq!(queue.dead_lettered(), vec![&key]);
            }
        }

        let err = queue.claim(&key).unwrap_err();
        prop_assert_eq!(
            err,
            VectorJobError::WrongPhase {
                key,
                phase: JobPhase::DeadLettered,
            }
        );
    }

    #[test]
    fn prop_unsigned_invalid_and_mismatched_artifacts_never_index_and_leave_claimed(
        content_byte in any::<u8>(),
        source_version in 0u64..10_000,
        digest_byte in any::<u8>(),
        mismatch_field in 0u8..3,
    ) {
        let mut queue = VectorJobQueue::new(2);
        let content_id = [content_byte; 32];
        let pipeline = pipeline_with(0, 1, 2, 3);
        let key = queue
            .enqueue(content_id, source_version, pipeline.clone(), [0x10; 32])
            .unwrap()
            .key()
            .clone();
        queue.claim(&key).unwrap();

        let accept = FixedVerifier { accept: true };
        let reject = FixedVerifier { accept: false };

        let unsigned = signed_artifact(content_id, source_version, pipeline.clone(), [digest_byte; 32], false);
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &accept).unwrap_err(),
            VectorJobError::UnsignedArtifact
        );

        let valid_shape = signed_artifact(content_id, source_version, pipeline.clone(), [digest_byte; 32], true);
        prop_assert_eq!(
            queue.complete(&key, &valid_shape, &reject).unwrap_err(),
            VectorJobError::InvalidSignature
        );

        let mut bad_lineage = valid_shape.clone();
        match mismatch_field {
            0 => bad_lineage.content_id[0] = bad_lineage.content_id[0].wrapping_add(1),
            1 => bad_lineage.source_version = bad_lineage.source_version.wrapping_add(1),
            _ => bad_lineage.pipeline.model_revision.push_str("-wrong"),
        }
        prop_assert_eq!(
            queue.complete(&key, &bad_lineage, &accept).unwrap_err(),
            VectorJobError::LineageMismatch { key: key.clone() }
        );

        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);
        prop_assert!(!queue.has_vector(&content_id, &pipeline));

        let indexed = queue.complete(&key, &valid_shape, &accept).unwrap();
        prop_assert!(indexed.is_indexed());
        prop_assert_eq!(indexed.record().vector_digest, [digest_byte; 32]);
        prop_assert_eq!(queue.vector_count(), 1);
        prop_assert!(queue.has_vector(&content_id, &pipeline));

        let replay = queue.complete(&key, &valid_shape, &accept).unwrap();
        prop_assert_eq!(replay, IndexOutcome::AlreadyIndexed(indexed.record().clone()));
        prop_assert_eq!(queue.vector_count(), 1);
    }

    #[test]
    fn prop_distinct_pipelines_isolated_and_newer_source_version_replaces_in_place(
        content_byte in any::<u8>(),
        v1 in 0u64..1000,
        v2_delta in 1u64..500,
        digest1 in any::<u8>(),
        digest2 in any::<u8>(),
        digest_other in any::<u8>(),
    ) {
        let mut queue = VectorJobQueue::new(2);
        let accept = FixedVerifier { accept: true };
        let content_id = [content_byte; 32];
        let p_a = pipeline_with(1, 1, 1, 1);
        let p_b = pipeline_with(1, 1, 2, 1);

        let k1 = queue.enqueue(content_id, v1, p_a.clone(), [1; 32]).unwrap().key().clone();
        queue.claim(&k1).unwrap();
        let a1 = signed_artifact(content_id, v1, p_a.clone(), [digest1; 32], true);
        queue.complete(&k1, &a1, &accept).unwrap();

        let k_other = queue.enqueue(content_id, v1, p_b.clone(), [2; 32]).unwrap().key().clone();
        queue.claim(&k_other).unwrap();
        let a_other = signed_artifact(content_id, v1, p_b.clone(), [digest_other; 32], true);
        queue.complete(&k_other, &a_other, &accept).unwrap();

        prop_assert_eq!(queue.vector_count(), 2);
        let stored_before = queue.vectors_for(&content_id);
        prop_assert_eq!(stored_before.len(), 2);
        prop_assert!(stored_before[0].pipeline < stored_before[1].pipeline);

        let v2 = v1.saturating_add(v2_delta);
        let k2 = queue.enqueue(content_id, v2, p_a.clone(), [3; 32]).unwrap().key().clone();
        queue.claim(&k2).unwrap();
        let a2 = signed_artifact(content_id, v2, p_a.clone(), [digest2; 32], true);
        queue.complete(&k2, &a2, &accept).unwrap();

        prop_assert_eq!(queue.vector_count(), 2);
        let rec_a = queue.vector(&content_id, &p_a).unwrap();
        prop_assert_eq!(rec_a.source_version, v2);
        prop_assert_eq!(rec_a.vector_digest, [digest2; 32]);
        let rec_b = queue.vector(&content_id, &p_b).unwrap();
        prop_assert_eq!(rec_b.source_version, v1);
        prop_assert_eq!(rec_b.vector_digest, [digest_other; 32]);
    }

    #[test]
    fn prop_phase_counts_and_lists_partition_all_jobs(
        ops in prop::collection::vec((0u8..4, 0u8..4), 1..40),
        budget in 1u32..=3,
    ) {
        let mut queue = VectorJobQueue::new(budget);
        let accept = FixedVerifier { accept: true };
        let mut keys = Vec::new();
        let mut next_idem: u8 = 0;

        for (op, slot) in ops {
            match op {
                0 => {
                    let cid = [slot; 32];
                    let pipe = pipeline_with(0, 0, slot % 2, 0);
                    let ver = u64::from(next_idem);
                    next_idem = next_idem.wrapping_add(1);
                    if let Ok(outcome) = queue.enqueue(cid, ver, pipe, [next_idem; 32]) {
                        let k = outcome.key().clone();
                        if !keys.contains(&k) {
                            keys.push(k);
                        }
                    }
                }
                1 if !keys.is_empty() => {
                    let k = &keys[usize::from(slot) % keys.len()];
                    let _ = queue.claim(k);
                }
                2 if !keys.is_empty() => {
                    let k = &keys[usize::from(slot) % keys.len()];
                    let _ = queue.fail(k);
                }
                _ if !keys.is_empty() => {
                    let k = &keys[usize::from(slot) % keys.len()];
                    let art = signed_artifact(k.content_id, k.source_version, k.pipeline.clone(), [slot; 32], true);
                    let _ = queue.complete(k, &art, &accept);
                }
                _ => {}
            }

            let queued = queue.count_in_phase(JobPhase::Queued);
            let claimed = queue.count_in_phase(JobPhase::Claimed);
            let indexed = queue.count_in_phase(JobPhase::Indexed);
            let dead = queue.count_in_phase(JobPhase::DeadLettered);
            prop_assert_eq!(queued + claimed + indexed + dead, queue.job_count());
            prop_assert_eq!(queue.queued_jobs().len(), queued);
            prop_assert_eq!(queue.claimed_jobs().len(), claimed);
            prop_assert_eq!(queue.dead_lettered().len(), dead);
        }
    }
}
