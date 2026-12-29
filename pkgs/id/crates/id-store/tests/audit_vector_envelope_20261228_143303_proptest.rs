//! Additive property-based tests for `id_store::vector_envelope`
//! (audit batch `id-store-audit-vector-envelope-20261228-143303-v1`, Refs #18279, #10171, #4405).

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId as IdContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{
    ArtifactVerifier, DerivedArtifact, IndexOutcome, JobKey, PipelineIdentity, VectorJobError,
    VectorJobQueue,
};
use proptest::prelude::*;

fn arb_segment() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._-]{1,20}"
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

fn sign_envelope(
    key_seed: u8,
    domain: &str,
    signer_id: &str,
    subject_profile: HashProfile,
    payload_profile: HashProfile,
    payload: &[u8],
    content_id: [u8; 32],
    source_version: u64,
    pipeline: &PipelineIdentity,
) -> Result<(Envelope, DerivedArtifact), TestCaseError> {
    let key = SigningKey::from_bytes(&[key_seed; 32]);
    let context = pipeline_context(pipeline, source_version)
        .ok_or_else(|| TestCaseError::fail("pipeline_context returned None for valid pipeline"))?;
    let payload_id = PayloadId::of(payload_profile, payload)
        .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err}")))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("u64 length conversion failed: {err}")))?;
    let body = Body {
        domain: domain.to_owned(),
        context,
        subject: Some(IdContentId::new(subject_profile, content_id)),
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    let envelope = Envelope::sign(body, payload.to_vec(), &key)
        .map_err(|err| TestCaseError::fail(format!("Envelope::sign failed: {err}")))?;
    let artifact = derived_artifact(&envelope, content_id, source_version, pipeline.clone())
        .ok_or_else(|| TestCaseError::fail("derived_artifact returned None"))?;
    Ok((envelope, artifact))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_legacy_atlas_utf8_profile_verifies_without_rehashing_under_blake3(
        pipeline in arb_pipeline(),
        chunk_text in "[A-Za-z0-9 .,_-]{1,64}",
        key_seed in 1u8..=250u8,
        content_byte in any::<u8>(),
        source_version in 1u64..=10_000u64,
    ) {
        let content_id = [content_byte; 32];
        let payload = chunk_text.as_bytes();
        let (envelope, artifact) = sign_envelope(
            key_seed,
            VECTOR_ARTIFACT_DOMAIN,
            "atlas-legacy-embed",
            HashProfile::RawBlake3_256,
            HashProfile::AtlasChunkSha256Utf8,
            payload,
            content_id,
            source_version,
            &pipeline,
        )?;

        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.register(envelope));
        prop_assert!(verifier.verify(&artifact));

        // Rehashing the same payload under BLAKE3 must NOT verify against the SHA-256 envelope.
        let blake3_digest = *blake3::hash(payload).as_bytes();
        prop_assert_ne!(blake3_digest, artifact.vector_digest);
        let mut rehashed = artifact;
        rehashed.vector_digest = blake3_digest;
        prop_assert!(!verifier.verify(&rehashed));
    }

    #[test]
    fn prop_verifier_register_idempotence_remove_and_clear_fail_closed(
        pipeline in arb_pipeline(),
        payload_a in prop::collection::vec(any::<u8>(), 1..=48),
        payload_b in prop::collection::vec(any::<u8>(), 1..=48),
        key_seed in 1u8..=250u8,
        source_version in 1u64..=10_000u64,
    ) {
        let (env_a, art_a) = sign_envelope(
            key_seed,
            VECTOR_ARTIFACT_DOMAIN,
            "embed-svc-a",
            HashProfile::RawBlake3_256,
            HashProfile::RawBlake3_256,
            &payload_a,
            [11u8; 32],
            source_version,
            &pipeline,
        )?;
        let (env_b, art_b) = sign_envelope(
            key_seed,
            VECTOR_ARTIFACT_DOMAIN,
            "embed-svc-b",
            HashProfile::RawBlake3_256,
            HashProfile::RawBlake3_256,
            &payload_b,
            [22u8; 32],
            source_version,
            &pipeline,
        )?;

        let digest_a = envelope_digest(&env_a)
            .ok_or_else(|| TestCaseError::fail("envelope_digest(env_a) returned None"))?;
        let digest_b = envelope_digest(&env_b)
            .ok_or_else(|| TestCaseError::fail("envelope_digest(env_b) returned None"))?;

        let mut verifier = EnvelopeArtifactVerifier::default();
        prop_assert!(verifier.is_empty());
        prop_assert_eq!(verifier.registered_len(), 0);

        prop_assert!(verifier.register(env_a.clone()));
        prop_assert!(verifier.register(env_b));
        prop_assert_eq!(verifier.registered_len(), 2);
        prop_assert!(!verifier.is_empty());
        prop_assert!(verifier.contains("embed-svc-a", &digest_a));
        prop_assert!(verifier.contains("embed-svc-b", &digest_b));

        // Re-registering an identical envelope is idempotent.
        prop_assert!(verifier.register(env_a));
        prop_assert_eq!(verifier.registered_len(), 2);
        prop_assert!(verifier.verify(&art_a));
        prop_assert!(verifier.verify(&art_b));

        // Removing env_a flips art_a to false while leaving art_b valid.
        let removed = verifier.remove("embed-svc-a", &digest_a);
        prop_assert!(removed.is_some());
        prop_assert_eq!(verifier.registered_len(), 1);
        prop_assert!(!verifier.contains("embed-svc-a", &digest_a));
        prop_assert!(!verifier.verify(&art_a));
        prop_assert!(verifier.verify(&art_b));

        // Clearing drops all envelopes and fails closed on remaining artifacts.
        verifier.clear();
        prop_assert!(verifier.is_empty());
        prop_assert_eq!(verifier.registered_len(), 0);
        prop_assert!(!verifier.verify(&art_b));
    }

    #[test]
    fn prop_with_dispatch_subject_profile_and_wrong_domain_rejected(
        pipeline in arb_pipeline(),
        payload in prop::collection::vec(any::<u8>(), 1..=48),
        key_seed in 1u8..=250u8,
        content_byte in any::<u8>(),
        source_version in 1u64..=10_000u64,
    ) {
        let content_id = [content_byte; 32];
        let mut verifier = EnvelopeArtifactVerifier::with_dispatch(
            ProfileDispatch::default(),
            HashProfile::AtlasChunkSha256Utf8,
        );
        prop_assert_eq!(verifier.subject_profile(), HashProfile::AtlasChunkSha256Utf8);

        // Matching subject profile verifies.
        let (env_match, art_match) = sign_envelope(
            key_seed,
            VECTOR_ARTIFACT_DOMAIN,
            "embed-svc",
            HashProfile::AtlasChunkSha256Utf8,
            HashProfile::RawBlake3_256,
            &payload,
            content_id,
            source_version,
            &pipeline,
        )?;
        prop_assert!(verifier.register(env_match));
        prop_assert!(verifier.verify(&art_match));

        // Mismatched subject profile fails closed.
        let (env_mismatch, art_mismatch) = sign_envelope(
            key_seed,
            VECTOR_ARTIFACT_DOMAIN,
            "embed-svc",
            HashProfile::RawBlake3_256,
            HashProfile::RawBlake3_256,
            &payload,
            content_id,
            source_version,
            &pipeline,
        )?;
        prop_assert!(verifier.register(env_mismatch));
        prop_assert!(!verifier.verify(&art_mismatch));

        // Cryptographically valid envelope with wrong domain fails closed.
        let (env_wrong_domain, art_wrong_domain) = sign_envelope(
            key_seed,
            "id/vector-artifact/v2",
            "embed-svc",
            HashProfile::AtlasChunkSha256Utf8,
            HashProfile::RawBlake3_256,
            &payload,
            content_id,
            source_version,
            &pipeline,
        )?;
        prop_assert!(verifier.register(env_wrong_domain));
        prop_assert!(!verifier.verify(&art_wrong_domain));
    }

    #[test]
    fn prop_envelope_digest_determinism_and_payload_mutation_sensitivity(
        pipeline in arb_pipeline(),
        payload in prop::collection::vec(any::<u8>(), 1..=48),
        key_seed in 1u8..=250u8,
        source_version in 1u64..=10_000u64,
    ) {
        let content_id = [33u8; 32];
        let (env, _art) = sign_envelope(
            key_seed,
            VECTOR_ARTIFACT_DOMAIN,
            "embed-svc",
            HashProfile::RawBlake3_256,
            HashProfile::RawBlake3_256,
            &payload,
            content_id,
            source_version,
            &pipeline,
        )?;

        let d1 = envelope_digest(&env)
            .ok_or_else(|| TestCaseError::fail("envelope_digest first call returned None"))?;
        let d2 = envelope_digest(&env)
            .ok_or_else(|| TestCaseError::fail("envelope_digest second call returned None"))?;
        prop_assert_eq!(d1, d2);

        let mut mutated = env;
        if let Some(first) = mutated.payload.first_mut() {
            *first ^= 0x5A;
        }
        let d_mut = envelope_digest(&mutated)
            .ok_or_else(|| TestCaseError::fail("envelope_digest mutated call returned None"))?;
        prop_assert_ne!(d1, d_mut);

        let art_mut = derived_artifact(&mutated, content_id, source_version, pipeline)
            .ok_or_else(|| TestCaseError::fail("derived_artifact(mutated) returned None"))?;
        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.register(mutated));
        prop_assert!(!verifier.verify(&art_mut));
    }

    #[test]
    fn prop_consumer_rejects_unregistered_and_tracks_registered_envelope_count(
        pipeline in arb_pipeline(),
        payload in prop::collection::vec(any::<u8>(), 1..=48),
        key_seed in 1u8..=250u8,
        content_byte in any::<u8>(),
        source_version in 1u64..=10_000u64,
    ) {
        let content_id = [content_byte; 32];
        let (envelope, artifact) = sign_envelope(
            key_seed,
            VECTOR_ARTIFACT_DOMAIN,
            "embed-worker",
            HashProfile::RawBlake3_256,
            HashProfile::RawBlake3_256,
            &payload,
            content_id,
            source_version,
            &pipeline,
        )?;

        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
        let key = JobKey {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
        };
        let _ = consumer
            .queue_mut()
            .enqueue(content_id, source_version, pipeline, [7u8; 32])
            .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err}")))?;
        consumer
            .queue_mut()
            .claim(&key)
            .map_err(|err| TestCaseError::fail(format!("claim failed: {err}")))?;

        prop_assert_eq!(consumer.registered_envelope_count(), 0);
        let pre_reg = consumer.complete(&key, &artifact);
        prop_assert!(matches!(pre_reg, Err(VectorJobError::InvalidSignature { .. })), "expected Err");
        prop_assert_eq!(consumer.queue().vector_count(), 0);

        prop_assert!(consumer.register_envelope(envelope));
        prop_assert_eq!(consumer.registered_envelope_count(), 1);
        let post_reg = consumer
            .complete(&key, &artifact)
            .map_err(|err| TestCaseError::fail(format!("complete failed after register: {err}")))?;
        prop_assert!(matches!(post_reg, IndexOutcome::Indexed(_)));
        prop_assert_eq!(consumer.queue().vector_count(), 1);
    }
}
