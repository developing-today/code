//! Pass-4 property-based tests for `vector_job` queue lifecycle state machine,
//! idempotency key conflict enforcement, signature/lineage guards, phase
//! partition invariants, and per-pipeline replacement semantics
//! (Refs #9084, #9113, #9138, #10171).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, ContentId, DerivedArtifact, EnqueueOutcome,
    IdempotencyKey, IndexOutcome, JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

#[derive(Debug)]
struct TagVerifier {
    expected_tag: u8,
}

impl ArtifactVerifier for TagVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        artifact
            .signature
            .as_ref()
            .is_some_and(|sig| sig.signature[0] == self.expected_tag)
    }
}

fn pipeline_strategy() -> BoxedStrategy<PipelineIdentity> {
    (
        prop_oneof![Just("openai"), Just("local"), Just("vertex")],
        prop_oneof![Just("embed-v1"), Just("embed-v2")],
        prop_oneof![Just("rev-a"), Just("rev-b")],
        prop_oneof![Just("prep-1"), Just("prep-2")],
    )
        .prop_map(
            |(provider, model, model_revision, preprocess_revision)| PipelineIdentity {
                provider: provider.to_owned(),
                model: model.to_owned(),
                model_revision: model_revision.to_owned(),
                preprocess_revision: preprocess_revision.to_owned(),
            },
        )
        .boxed()
}

fn id32_strategy() -> BoxedStrategy<[u8; 32]> {
    (0u8..=8u8).prop_map(|b| [b; 32]).boxed()
}

fn make_artifact(
    content_id: ContentId,
    source_version: u64,
    pipeline: PipelineIdentity,
    digest_byte: u8,
    sig_byte: Option<u8>,
) -> DerivedArtifact {
    DerivedArtifact {
        content_id,
        source_version,
        pipeline,
        vector_digest: [digest_byte; 32],
        signature: sig_byte.map(|b| ArtifactSignature {
            signer: "worker-1".to_owned(),
            signature: [b; 32],
        }),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `VectorJobQueue` must clamp `max_attempts == 0` to `1`, coalesce
    /// duplicate deliveries, reject conflicting idempotency keys, keep jobs
    /// `Claimed` on unsigned/invalid/mismatched artifacts, dead-letter strictly
    /// at `attempts == max_attempts`, and make `complete` idempotent.
    #[test]
    fn prop_queue_lifecycle_state_machine_invariants(
        raw_max_attempts in 0u32..=4u32,
        content_id in id32_strategy(),
        source_version in 1u64..=100u64,
        pipeline in pipeline_strategy(),
        idem_seed in 0u8..=200u8,
        digest_byte in any::<u8>(),
    ) {
        let mut q = VectorJobQueue::new(raw_max_attempts);
        let budget = raw_max_attempts.max(1);
        prop_assert_eq!(q.max_attempts(), budget);
        prop_assert!(q.is_empty());

        let idem: IdempotencyKey = [idem_seed; 32];
        let alt_idem: IdempotencyKey = [idem_seed.wrapping_add(1); 32];

        // First enqueue queues the job.
        let outcome = q
            .enqueue(content_id, source_version, pipeline.clone(), idem)
            .expect("initial enqueue");
        prop_assert!(outcome.is_queued());
        let key = outcome.key().clone();
        prop_assert_eq!(q.phase(&key), Some(JobPhase::Queued));
        prop_assert_eq!(q.attempts(&key), Some(0));
        prop_assert_eq!(q.remaining_attempts(&key), Some(budget));

        // Redelivery with same or different idempotency key coalesces to Duplicate.
        let dup_same = q
            .enqueue(content_id, source_version, pipeline.clone(), idem)
            .expect("dup same idem");
        prop_assert!(dup_same.is_duplicate());
        let dup_alt = q
            .enqueue(content_id, source_version, pipeline.clone(), alt_idem)
            .expect("dup alt idem");
        prop_assert!(dup_alt.is_duplicate());

        // Presenting `idem` for a different source_version must fail with IdempotencyKeyConflict.
        let conflict = q.enqueue(content_id, source_version + 1, pipeline.clone(), idem);
        prop_assert!(matches!(
            conflict,
            Err(VectorJobError::IdempotencyKeyConflict(k)) if k == idem
        ));

        // Claim + fail `budget - 1` times: job returns to Queued each time.
        for attempt in 1..budget {
            q.claim(&key).expect("claim before retry");
            prop_assert_eq!(q.phase(&key), Some(JobPhase::Claimed));
            prop_assert_eq!(q.attempts(&key), Some(attempt));
            prop_assert_eq!(q.remaining_attempts(&key), Some(budget - attempt));
            // Double-claiming a Claimed job fails with WrongPhase.
            let double_claim = matches!(
                q.claim(&key),
                Err(VectorJobError::WrongPhase { phase: JobPhase::Claimed, .. })
            );
            prop_assert!(double_claim);
            let phase = q.fail(&key).expect("fail returns to queued");
            prop_assert_eq!(phase, JobPhase::Queued);
        }

        // Claim final attempt and test fail-closed artifact rejections before valid completion.
        q.claim(&key).expect("final claim");
        let verifier = TagVerifier { expected_tag: 0xAA };

        // Unsigned artifact rejected; job stays Claimed and no vector stored.
        let unsigned = make_artifact(content_id, source_version, pipeline.clone(), digest_byte, None);
        prop_assert!(matches!(
            q.complete(&key, &unsigned, &verifier),
            Err(VectorJobError::UnsignedArtifact)
        ));
        prop_assert_eq!(q.phase(&key), Some(JobPhase::Claimed));
        prop_assert!(!q.has_vector(&content_id, &pipeline));

        // Bad signature rejected; job stays Claimed.
        let bad_sig = make_artifact(
            content_id,
            source_version,
            pipeline.clone(),
            digest_byte,
            Some(0x55),
        );
        prop_assert!(matches!(
            q.complete(&key, &bad_sig, &verifier),
            Err(VectorJobError::InvalidSignature)
        ));
        prop_assert_eq!(q.phase(&key), Some(JobPhase::Claimed));

        // Lineage mismatch rejected; job stays Claimed.
        let wrong_ver = make_artifact(
            content_id,
            source_version + 1,
            pipeline.clone(),
            digest_byte,
            Some(0xAA),
        );
        let lineage_mismatch = matches!(
            q.complete(&key, &wrong_ver, &verifier),
            Err(VectorJobError::LineageMismatch { .. })
        );
        prop_assert!(lineage_mismatch);
        prop_assert_eq!(q.phase(&key), Some(JobPhase::Claimed));

        // Valid artifact succeeds and indexes the vector.
        let valid = make_artifact(
            content_id,
            source_version,
            pipeline.clone(),
            digest_byte,
            Some(0xAA),
        );
        let idx_out = q.complete(&key, &valid, &verifier).expect("valid complete");
        prop_assert!(idx_out.is_indexed());
        prop_assert_eq!(idx_out.record().vector_digest, [digest_byte; 32]);
        prop_assert_eq!(q.phase(&key), Some(JobPhase::Indexed));
        prop_assert!(JobPhase::Indexed.is_terminal());
        prop_assert!(!JobPhase::Indexed.is_in_flight());

        // Re-completing an already-indexed job is idempotent.
        let again = q.complete(&key, &valid, &verifier).expect("already indexed");
        prop_assert!(again.is_already_indexed());
        prop_assert_eq!(again.record(), idx_out.record());
    }

    /// Phase counts must partition `job_count()`, failing on the final attempt
    /// must dead-letter, and completing a newer source version for the same
    /// `(content_id, pipeline)` must replace the stored vector in place.
    #[test]
    fn prop_phase_partition_and_pipeline_replacement_invariants(
        content_id in id32_strategy(),
        p1 in pipeline_strategy(),
        p2 in pipeline_strategy(),
        v1 in 1u64..=50u64,
        v2_delta in 1u64..=50u64,
        d1 in any::<u8>(),
        d2 in any::<u8>(),
    ) {
        let mut q = VectorJobQueue::new(1);
        let verifier = TagVerifier { expected_tag: 0x77 };

        // Job 1: indexed at v1 under p1
        let k1 = q
            .enqueue(content_id, v1, p1.clone(), [1u8; 32])
            .expect("enq k1")
            .key()
            .clone();
        q.claim(&k1).expect("claim k1");
        let a1 = make_artifact(content_id, v1, p1.clone(), d1, Some(0x77));
        q.complete(&k1, &a1, &verifier).expect("complete k1");

        // Job 2: newer version v1 + v2_delta under same (content_id, p1) replaces vector in place
        let v2 = v1 + v2_delta;
        let k2 = q
            .enqueue(content_id, v2, p1.clone(), [2u8; 32])
            .expect("enq k2")
            .key()
            .clone();
        q.claim(&k2).expect("claim k2");
        let a2 = make_artifact(content_id, v2, p1.clone(), d2, Some(0x77));
        q.complete(&k2, &a2, &verifier).expect("complete k2");

        prop_assert_eq!(q.vector_count(), 1);
        let stored = q.vector(&content_id, &p1).expect("stored vector").clone();
        prop_assert_eq!(stored.source_version, v2);
        prop_assert_eq!(stored.vector_digest, [d2; 32]);

        // Job 3: dead-lettered under (content_id, p2) at v2 + 1
        let k3 = q
            .enqueue(content_id, v2 + 1, p2.clone(), [3u8; 32])
            .expect("enq k3")
            .key()
            .clone();
        q.claim(&k3).expect("claim k3");
        let dl_phase = q.fail(&k3).expect("fail -> dead-letter");
        prop_assert_eq!(dl_phase, JobPhase::DeadLettered);
        prop_assert_eq!(q.dead_lettered(), vec![&k3]);

        // Job 4: left queued
        let k4 = q
            .enqueue(content_id, v2 + 2, p2, [4u8; 32])
            .expect("enq k4")
            .key()
            .clone();
        prop_assert_eq!(q.queued_jobs(), vec![&k4]);

        // Exact phase partition invariant
        let total_partition = q.queued_jobs().len()
            + q.claimed_jobs().len()
            + q.dead_lettered().len()
            + q.count_in_phase(JobPhase::Indexed);
        prop_assert_eq!(total_partition, q.job_count());
        prop_assert_eq!(q.count_in_phase(JobPhase::Queued), q.queued_jobs().len());
        prop_assert_eq!(q.count_in_phase(JobPhase::Claimed), q.claimed_jobs().len());
        prop_assert_eq!(q.count_in_phase(JobPhase::DeadLettered), q.dead_lettered().len());
        prop_assert_eq!(q.vectors_for(&content_id).len(), 1);
        let queued_outcome = EnqueueOutcome::Queued(k1.clone());
        prop_assert_eq!(queued_outcome.key(), &k1);
        let indexed_outcome = IndexOutcome::Indexed(stored.clone());
        prop_assert_eq!(indexed_outcome.record(), &stored);
    }
}
