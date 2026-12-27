//! Cross-module property-based tests for `id_store::vector_envelope` and
//! `id_store::vector_job` (Refs #4405).
//!
//! Exercises canonical `pipeline_context` encoding/rejection, `VectorJobQueue`
//! enqueue idempotence, idempotency-key conflict detection, bounded attempt
//! budgets and dead-lettering, `EnvelopeArtifactVerifier` signature and lineage
//! binding, `VectorArtifactConsumer` pre-index rejection gates, model-revision
//! vector space separation, and in-place source-version replacement.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId as IdContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{
    ArtifactVerifier, DerivedArtifact, IndexOutcome, JobKey, JobPhase,
    PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,12}"
}

fn arb_pipeline() -> impl Strategy<Value = PipelineIdentity> {
    (arb_segment(), arb_segment(), arb_segment(), arb_segment()).prop_map(
        |(provider, model, model_revision, preprocess_revision)| PipelineIdentity {
            provider,
            model,
            model_revision,
            preprocess_revision,
        },
    )
}

fn build_signed_artifact(
    seed: [u8; 32],
    signer_id: &str,
    pipeline: &PipelineIdentity,
    content: [u8; 32],
    source_version: u64,
    payload: &[u8],
) -> Result<(Envelope, DerivedArtifact), TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    let context = pipeline_context(pipeline, source_version)
        .ok_or_else(|| TestCaseError::fail(String::from("expected valid pipeline_context")))?;
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload)
        .map_err(|err| TestCaseError::fail(format!("PayloadId::of: {err}")))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("payload len: {err}")))?;
    let body = Body {
        domain: String::from(VECTOR_ARTIFACT_DOMAIN),
        context,
        subject: Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        graph: None,
        predecessor: None,
        signer_id: String::from(signer_id),
        key: key.verifying_key().to_bytes(),
        suite: String::from(SUITE_ED25519),
        payload_id,
        payload_length,
    };
    let envelope = Envelope::sign(body, payload.to_vec(), &key)
        .map_err(|err| TestCaseError::fail(format!("Envelope::sign: {err}")))?;
    let artifact = derived_artifact(&envelope, content, source_version, pipeline.clone())
        .ok_or_else(|| TestCaseError::fail(String::from("derived_artifact returned None")))?;
    Ok((envelope, artifact))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_pipeline_context_canonical_and_rejects_empty_or_pipe(
        p1 in arb_pipeline(),
        p2 in arb_pipeline(),
        v1 in any::<u64>(),
        v2 in any::<u64>(),
        bad_field in 0u8..4u8,
        use_pipe in any::<bool>(),
    ) {
        let ctx1 = pipeline_context(&p1, v1)
            .ok_or_else(|| TestCaseError::fail(String::from("valid p1 returned None")))?;
        let ctx2 = pipeline_context(&p2, v2)
            .ok_or_else(|| TestCaseError::fail(String::from("valid p2 returned None")))?;
        prop_assert!(ctx1.starts_with("v1|"));
        prop_assert_eq!(ctx1 == ctx2, (p1 == p2 && v1 == v2));

        let mut bad = p1;
        let poisoned = if use_pipe {
            String::from("bad|val")
        } else {
            String::new()
        };
        match bad_field {
            0 => bad.provider = poisoned,
            1 => bad.model = poisoned,
            2 => bad.model_revision = poisoned,
            _ => bad.preprocess_revision = poisoned,
        }
        prop_assert!(pipeline_context(&bad, v1).is_none());
    }

    #[test]
    fn prop_vector_job_queue_idempotence_conflict_and_attempt_budget(
        content1 in prop::array::uniform32(any::<u8>()),
        content2 in prop::array::uniform32(any::<u8>()),
        idem1 in prop::array::uniform32(any::<u8>()),
        idem2 in prop::array::uniform32(any::<u8>()),
        pipeline in arb_pipeline(),
        source_version in any::<u64>(),
        max_attempts in 0u32..5u32,
    ) {
        prop_assume!(content1 != content2);
        prop_assume!(idem1 != idem2);

        let mut queue = VectorJobQueue::new(max_attempts);
        let effective_max = max_attempts.max(1);
        prop_assert_eq!(queue.max_attempts(), effective_max);
        prop_assert!(queue.is_empty());

        let first = queue
            .enqueue(content1, source_version, pipeline.clone(), idem1)
            .map_err(|err| TestCaseError::fail(format!("first enqueue: {err}")))?;
        prop_assert!(first.is_queued());
        let key = first.key().clone();
        prop_assert_eq!(queue.job_count(), 1);

        // Same idempotency key coalesces as Duplicate.
        let dup_same_key = queue
            .enqueue(content1, source_version, pipeline.clone(), idem1)
            .map_err(|err| TestCaseError::fail(format!("dup same key: {err}")))?;
        prop_assert!(dup_same_key.is_duplicate());
        prop_assert_eq!(dup_same_key.key(), &key);

        // Different idempotency key for same job also coalesces as Duplicate.
        let dup_new_key = queue
            .enqueue(content1, source_version, pipeline.clone(), idem2)
            .map_err(|err| TestCaseError::fail(format!("dup new key: {err}")))?;
        prop_assert!(dup_new_key.is_duplicate());
        prop_assert_eq!(queue.job_count(), 1);

        // Reusing idem1 for a different job rejects with IdempotencyKeyConflict.
        prop_assert_eq!(
            queue.enqueue(content2, source_version, pipeline, idem1),
            Err(VectorJobError::IdempotencyKeyConflict(idem1))
        );

        // Exhausting attempts transitions to DeadLettered on the final failure.
        for attempt in 1..=effective_max {
            queue
                .claim(&key)
                .map_err(|err| TestCaseError::fail(format!("claim {attempt}: {err}")))?;
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            let next_phase = queue
                .fail(&key)
                .map_err(|err| TestCaseError::fail(format!("fail {attempt}: {err}")))?;
            if attempt < effective_max {
                prop_assert_eq!(next_phase, JobPhase::Queued);
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
            }
        }
        prop_assert_eq!(queue.remaining_attempts(&key), Some(0));
        prop_assert_eq!(queue.dead_lettered(), vec![&key]);
        prop_assert_eq!(queue.count_in_phase(JobPhase::DeadLettered), 1);
    }

    #[test]
    fn prop_envelope_verifier_accepts_valid_and_rejects_tampered_fields(
        seed in prop::array::uniform32(any::<u8>()),
        content in prop::array::uniform32(any::<u8>()),
        source_version in any::<u64>(),
        pipeline in arb_pipeline(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (envelope, artifact) =
            build_signed_artifact(seed, "embed-svc", &pipeline, content, source_version, &payload)?;
        let digest = envelope_digest(&envelope)
            .ok_or_else(|| TestCaseError::fail(String::from("envelope_digest returned None")))?;

        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.is_empty());
        prop_assert!(verifier.register(envelope));
        prop_assert_eq!(verifier.registered_len(), 1);
        prop_assert!(verifier.contains("embed-svc", &digest));
        prop_assert!(verifier.verify(&artifact));

        // Tampered source_version fails verification.
        let mut wrong_ver = artifact.clone();
        wrong_ver.source_version = source_version.wrapping_add(1);
        prop_assert!(!verifier.verify(&wrong_ver));

        // Tampered vector_digest fails verification.
        let mut wrong_digest = artifact.clone();
        wrong_digest.vector_digest[0] ^= 0xFF;
        prop_assert!(!verifier.verify(&wrong_digest));

        // Tampered content_id fails verification.
        let mut wrong_content = artifact.clone();
        wrong_content.content_id[0] ^= 0xFF;
        prop_assert!(!verifier.verify(&wrong_content));

        // Stripped signature fails verification.
        let mut unsigned = artifact.clone();
        unsigned.signature = None;
        prop_assert!(!verifier.verify(&unsigned));

        // Removing the envelope invalidates subsequent verification.
        prop_assert!(verifier.remove("embed-svc", &digest).is_some());
        prop_assert!(verifier.is_empty());
        prop_assert!(!verifier.verify(&artifact));
    }

    #[test]
    fn prop_consumer_end_to_end_signing_rejection_and_already_indexed_idempotence(
        seed in prop::array::uniform32(any::<u8>()),
        content in prop::array::uniform32(any::<u8>()),
        idem in prop::array::uniform32(any::<u8>()),
        source_version in any::<u64>(),
        pipeline in arb_pipeline(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (envelope, artifact) =
            build_signed_artifact(seed, "embed-svc", &pipeline, content, source_version, &payload)?;
        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
        let key = JobKey {
            content_id: content,
            source_version,
            pipeline,
        };
        consumer
            .queue_mut()
            .enqueue(content, source_version, key.pipeline.clone(), idem)
            .map_err(|err| TestCaseError::fail(format!("enqueue: {err}")))?;
        consumer
            .queue_mut()
            .claim(&key)
            .map_err(|err| TestCaseError::fail(format!("claim: {err}")))?;

        // Unsigned artifact is rejected before indexing and leaves job claimed.
        let mut unsigned = artifact.clone();
        unsigned.signature = None;
        prop_assert_eq!(
            consumer.complete(&key, &unsigned),
            Err(VectorJobError::UnsignedArtifact)
        );
        prop_assert_eq!(consumer.queue().vector_count(), 0);
        prop_assert_eq!(consumer.queue().phase(&key), Some(JobPhase::Claimed));

        // Unregistered signed artifact is rejected before indexing.
        prop_assert_eq!(
            consumer.complete(&key, &artifact),
            Err(VectorJobError::InvalidSignature)
        );
        prop_assert_eq!(consumer.queue().vector_count(), 0);
        prop_assert_eq!(consumer.queue().phase(&key), Some(JobPhase::Claimed));

        // Registering the envelope allows completion and stores exactly one vector.
        prop_assert!(consumer.register_envelope(envelope));
        prop_assert_eq!(consumer.registered_envelope_count(), 1);
        let first = consumer
            .complete(&key, &artifact)
            .map_err(|err| TestCaseError::fail(format!("complete: {err}")))?;
        prop_assert!(first.is_indexed());
        prop_assert_eq!(consumer.queue().vector_count(), 1);
        prop_assert_eq!(consumer.queue().phase(&key), Some(JobPhase::Indexed));

        // Second completion is idempotent (AlreadyIndexed).
        let second = consumer
            .complete(&key, &artifact)
            .map_err(|err| TestCaseError::fail(format!("second complete: {err}")))?;
        prop_assert!(second.is_already_indexed());
        prop_assert_eq!(second.record(), first.record());
        prop_assert_eq!(consumer.queue().vector_count(), 1);
    }

    #[test]
    fn prop_consumer_separates_model_revisions_and_replaces_newer_source_version(
        seed in prop::array::uniform32(any::<u8>()),
        content in prop::array::uniform32(any::<u8>()),
        base_pipeline in arb_pipeline(),
        v1 in 1u64..1000u64,
        payload1 in prop::collection::vec(any::<u8>(), 1..32),
        payload2 in prop::collection::vec(any::<u8>(), 1..32),
        payload3 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut p2 = base_pipeline.clone();
        p2.model_revision = format!("{}-next", base_pipeline.model_revision);
        let v2 = v1 + 1;

        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));

        // Complete v1 under base_pipeline.
        let (env1, art1) =
            build_signed_artifact(seed, "embed-svc", &base_pipeline, content, v1, &payload1)?;
        let k1 = JobKey {
            content_id: content,
            source_version: v1,
            pipeline: base_pipeline.clone(),
        };
        consumer
            .queue_mut()
            .enqueue(content, v1, base_pipeline.clone(), [1u8; 32])
            .map_err(|err| TestCaseError::fail(format!("enqueue k1: {err}")))?;
        consumer
            .queue_mut()
            .claim(&k1)
            .map_err(|err| TestCaseError::fail(format!("claim k1: {err}")))?;
        prop_assert!(consumer.register_envelope(env1));
        consumer
            .complete(&k1, &art1)
            .map_err(|err| TestCaseError::fail(format!("complete k1: {err}")))?;

        // Complete v1 under p2 (different model_revision) -> separate vector space.
        let (env2, art2) =
            build_signed_artifact(seed, "embed-svc", &p2, content, v1, &payload2)?;
        let k2 = JobKey {
            content_id: content,
            source_version: v1,
            pipeline: p2.clone(),
        };
        consumer
            .queue_mut()
            .enqueue(content, v1, p2.clone(), [2u8; 32])
            .map_err(|err| TestCaseError::fail(format!("enqueue k2: {err}")))?;
        consumer
            .queue_mut()
            .claim(&k2)
            .map_err(|err| TestCaseError::fail(format!("claim k2: {err}")))?;
        prop_assert!(consumer.register_envelope(env2));
        consumer
            .complete(&k2, &art2)
            .map_err(|err| TestCaseError::fail(format!("complete k2: {err}")))?;

        prop_assert_eq!(consumer.queue().vector_count(), 2);
        prop_assert_eq!(consumer.queue().vectors_for(&content).len(), 2);

        // Complete newer source_version v2 under base_pipeline -> replaces in place (count stays 2).
        let (env3, art3) =
            build_signed_artifact(seed, "embed-svc", &base_pipeline, content, v2, &payload3)?;
        let k3 = JobKey {
            content_id: content,
            source_version: v2,
            pipeline: base_pipeline.clone(),
        };
        consumer
            .queue_mut()
            .enqueue(content, v2, base_pipeline.clone(), [3u8; 32])
            .map_err(|err| TestCaseError::fail(format!("enqueue k3: {err}")))?;
        consumer
            .queue_mut()
            .claim(&k3)
            .map_err(|err| TestCaseError::fail(format!("claim k3: {err}")))?;
        prop_assert!(consumer.register_envelope(env3));
        consumer
            .complete(&k3, &art3)
            .map_err(|err| TestCaseError::fail(format!("complete k3: {err}")))?;

        prop_assert_eq!(consumer.queue().vector_count(), 2);
        let updated = consumer
            .queue()
            .vector(&content, &base_pipeline)
            .ok_or_else(|| TestCaseError::fail(String::from("missing updated base_pipeline record")))?;
        prop_assert_eq!(updated.source_version, v2);
        prop_assert_eq!(updated.vector_digest, art3.vector_digest);
        prop_assert!(consumer.queue().has_vector(&content, &p2));
    }

    #[test]
    fn prop_consumer_lineage_mismatch_precedes_signature_and_preserves_claim(
        seed in prop::array::uniform32(any::<u8>()),
        content in prop::array::uniform32(any::<u8>()),
        source_version in 0u64..10_000u64,
        pipeline in arb_pipeline(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
        let key = JobKey {
            content_id: content,
            source_version,
            pipeline: pipeline.clone(),
        };
        consumer
            .queue_mut()
            .enqueue(content, source_version, pipeline.clone(), [4u8; 32])
            .map_err(|err| TestCaseError::fail(format!("enqueue: {err}")))?;
        consumer
            .queue_mut()
            .claim(&key)
            .map_err(|err| TestCaseError::fail(format!("claim: {err}")))?;

        let (wrong_env, wrong_art) = build_signed_artifact(
            seed,
            "embed-svc",
            &pipeline,
            content,
            source_version.wrapping_add(1),
            &payload,
        )?;
        prop_assert!(consumer.register_envelope(wrong_env));
        prop_assert_eq!(
            consumer.complete(&key, &wrong_art),
            Err(VectorJobError::LineageMismatch { key: key.clone() })
        );
        prop_assert_eq!(consumer.queue().vector_count(), 0);
        prop_assert_eq!(consumer.queue().phase(&key), Some(JobPhase::Claimed));

        // Presenting the matching signed artifact still completes the claimed job.
        let (good_env, good_art) =
            build_signed_artifact(seed, "embed-svc", &pipeline, content, source_version, &payload)?;
        prop_assert!(consumer.register_envelope(good_env));
        let outcome = consumer
            .complete(&key, &good_art)
            .map_err(|err| TestCaseError::fail(format!("good complete: {err}")))?;
        prop_assert!(matches!(outcome, IndexOutcome::Indexed(_)));
    }
}
