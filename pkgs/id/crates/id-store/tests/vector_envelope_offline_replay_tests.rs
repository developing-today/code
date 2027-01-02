//! Defensive offline-replay verification tests for `id-store::vector_envelope`
//! (`Refs #18279`, `Refs #10171`).
//!
//! Covers cross-domain envelope substitution, missing/mismatched subject
//! profiles, restricted `ProfileDispatch` policy and payload-size budget
//! enforcement, pipe-delimiter injection across all `PipelineIdentity` fields,
//! cross-pipeline and cross-version replay rejection, registration idempotence
//! and cache eviction fail-closed behavior, and replay-idempotent job
//! completion with monotonic version replacement.

use ed25519_dalek::SigningKey;

use id_core::hash_profile::{DEFAULT_MAX_CONTENT_BYTES, ProfileDispatch};
use id_core::id_shape::{ContentId as IdContentId, HashProfile, ParsePolicy};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, IndexOutcome, JobKey, JobPhase,
    PipelineIdentity, VectorJobError, VectorJobQueue,
};

type TestResult = Result<(), String>;

fn sample_pipeline() -> PipelineIdentity {
    PipelineIdentity {
        provider: "bge".to_owned(),
        model: "bge-m3".to_owned(),
        model_revision: "1.0".to_owned(),
        preprocess_revision: "chunk-v2".to_owned(),
    }
}

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn build_body(
    key: &SigningKey,
    domain: &str,
    context: String,
    subject: Option<IdContentId>,
    payload: &[u8],
    profile: HashProfile,
) -> Result<Body, String> {
    let payload_id = PayloadId::of(profile, payload)
        .map_err(|err| format!("failed to construct PayloadId: {err}"))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| format!("payload length overflow: {err}"))?;
    Ok(Body {
        domain: domain.to_owned(),
        context,
        subject,
        graph: None,
        predecessor: None,
        signer_id: "embed-service".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    })
}

fn sign_envelope(
    key: &SigningKey,
    body: Body,
    payload: &[u8],
) -> Result<Envelope, String> {
    Envelope::sign(body, payload.to_vec(), key)
        .map_err(|err| format!("failed to sign envelope: {err}"))
}

fn make_claimed_consumer(
    content: [u8; 32],
    source_version: u64,
    pipeline: &PipelineIdentity,
) -> Result<(VectorArtifactConsumer, JobKey), String> {
    let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
    let key = JobKey {
        content_id: content,
        source_version,
        pipeline: pipeline.clone(),
    };
    consumer
        .queue_mut()
        .enqueue(content, source_version, pipeline.clone(), [0x99u8; 32])
        .map_err(|err| format!("enqueue failed: {err}"))?;
    consumer
        .queue_mut()
        .claim(&key)
        .map_err(|err| format!("claim failed: {err}"))?;
    Ok((consumer, key))
}

#[test]
fn offline_replay_rejects_cross_domain_envelope_substitution() -> TestResult {
    let key = signing_key(11);
    let pipeline = sample_pipeline();
    let content = [0x11u8; 32];
    let payload = b"vector-payload-domain-check";
    let context = pipeline_context(&pipeline, 7)
        .ok_or_else(|| "expected valid pipeline context".to_owned())?;

    let wrong_domain_body = build_body(
        &key,
        "id/other-artifact/v1",
        context,
        Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        payload,
        HashProfile::RawBlake3_256,
    )?;
    let envelope = sign_envelope(&key, wrong_domain_body, payload)?;
    let artifact = derived_artifact(&envelope, content, 7, pipeline.clone())
        .ok_or_else(|| "expected derived artifact".to_owned())?;

    let mut verifier = EnvelopeArtifactVerifier::new();
    assert!(verifier.register(envelope.clone()));
    assert!(!verifier.verify(&artifact));

    let (mut consumer, job_key) = make_claimed_consumer(content, 7, &pipeline)?;
    assert!(consumer.register_envelope(envelope));
    assert_eq!(
        consumer.complete(&job_key, &artifact),
        Err(VectorJobError::InvalidSignature)
    );
    assert_eq!(consumer.queue().vector_count(), 0);
    assert_eq!(consumer.queue().phase(&job_key), Some(JobPhase::Claimed));
    Ok(())
}

#[test]
fn offline_replay_rejects_missing_subject_and_subject_profile_mismatch() -> TestResult {
    let key = signing_key(12);
    let pipeline = sample_pipeline();
    let content_a = [0x21u8; 32];
    let content_b = [0x22u8; 32];
    let payload = b"vector-payload-subject-check";
    let context = pipeline_context(&pipeline, 3)
        .ok_or_else(|| "expected valid pipeline context".to_owned())?;

    // Missing subject (`None`) must fail closed even when signature is valid.
    let no_subject_body = build_body(
        &key,
        VECTOR_ARTIFACT_DOMAIN,
        context.clone(),
        None,
        payload,
        HashProfile::RawBlake3_256,
    )?;
    let no_subject_env = sign_envelope(&key, no_subject_body, payload)?;
    let no_subject_artifact = derived_artifact(&no_subject_env, content_a, 3, pipeline.clone())
        .ok_or_else(|| "expected derived artifact for missing subject".to_owned())?;

    let mut default_verifier = EnvelopeArtifactVerifier::new();
    assert_eq!(
        default_verifier.subject_profile(),
        HashProfile::RawBlake3_256
    );
    assert!(default_verifier.register(no_subject_env));
    assert!(!default_verifier.verify(&no_subject_artifact));

    // Bound to `content_a` under `RawBlake3_256`: verifies on default verifier,
    // fails closed on a verifier expecting `AtlasChunkSha256Utf8` subjects, and
    // fails closed when replayed against `content_b`.
    let bound_body = build_body(
        &key,
        VECTOR_ARTIFACT_DOMAIN,
        context,
        Some(IdContentId::new(HashProfile::RawBlake3_256, content_a)),
        payload,
        HashProfile::RawBlake3_256,
    )?;
    let bound_env = sign_envelope(&key, bound_body, payload)?;
    let bound_artifact = derived_artifact(&bound_env, content_a, 3, pipeline)
        .ok_or_else(|| "expected derived artifact for bound subject".to_owned())?;

    assert!(default_verifier.register(bound_env.clone()));
    assert!(default_verifier.verify(&bound_artifact));

    let mut cross_content_artifact = bound_artifact.clone();
    cross_content_artifact.content_id = content_b;
    assert!(!default_verifier.verify(&cross_content_artifact));

    let mut atlas_subject_verifier = EnvelopeArtifactVerifier::with_dispatch(
        ProfileDispatch::default(),
        HashProfile::AtlasChunkSha256Utf8,
    );
    assert_eq!(
        atlas_subject_verifier.subject_profile(),
        HashProfile::AtlasChunkSha256Utf8
    );
    assert!(atlas_subject_verifier.register(bound_env));
    assert!(!atlas_subject_verifier.verify(&bound_artifact));
    Ok(())
}

#[test]
fn offline_replay_enforces_restricted_profile_dispatch_and_payload_budget() -> TestResult {
    let key = signing_key(13);
    let pipeline = sample_pipeline();
    let content = [0x31u8; 32];
    let context = pipeline_context(&pipeline, 5)
        .ok_or_else(|| "expected valid pipeline context".to_owned())?;

    // Legacy AtlasChunkSha256Utf8 payload verifies on default dispatch but fails
    // closed when ProfileDispatch admits only RawBlake3_256.
    let legacy_payload = b"legacy-utf8-vector-chunk";
    let legacy_body = build_body(
        &key,
        VECTOR_ARTIFACT_DOMAIN,
        context.clone(),
        Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        legacy_payload,
        HashProfile::AtlasChunkSha256Utf8,
    )?;
    let legacy_env = sign_envelope(&key, legacy_body, legacy_payload)?;
    let legacy_artifact = derived_artifact(&legacy_env, content, 5, pipeline.clone())
        .ok_or_else(|| "expected derived artifact for legacy payload".to_owned())?;

    let mut permissive = EnvelopeArtifactVerifier::new();
    assert!(permissive.register(legacy_env.clone()));
    assert!(permissive.verify(&legacy_artifact));

    let mut raw_only = EnvelopeArtifactVerifier::with_dispatch(
        ProfileDispatch::new(
            ParsePolicy::only(HashProfile::RawBlake3_256),
            DEFAULT_MAX_CONTENT_BYTES,
        ),
        HashProfile::RawBlake3_256,
    );
    assert!(raw_only.register(legacy_env));
    assert!(!raw_only.verify(&legacy_artifact));

    // Payload exceeding ProfileDispatch max_content_bytes must fail closed.
    let oversized_payload = b"payload-exceeding-4-byte-budget";
    let raw_body = build_body(
        &key,
        VECTOR_ARTIFACT_DOMAIN,
        context,
        Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        oversized_payload,
        HashProfile::RawBlake3_256,
    )?;
    let raw_env = sign_envelope(&key, raw_body, oversized_payload)?;
    let raw_artifact = derived_artifact(&raw_env, content, 5, pipeline)
        .ok_or_else(|| "expected derived artifact for raw payload".to_owned())?;

    let mut tiny_budget = EnvelopeArtifactVerifier::with_dispatch(
        ProfileDispatch::new(ParsePolicy::ALL, 4),
        HashProfile::RawBlake3_256,
    );
    assert!(tiny_budget.register(raw_env));
    assert!(!tiny_budget.verify(&raw_artifact));
    Ok(())
}

#[test]
fn offline_replay_rejects_pipe_injection_and_empty_fields_across_all_pipeline_slots() -> TestResult {
    let base = sample_pipeline();
    let invalid_pipelines = [
        PipelineIdentity {
            provider: String::new(),
            ..base.clone()
        },
        PipelineIdentity {
            model: String::new(),
            ..base.clone()
        },
        PipelineIdentity {
            model_revision: String::new(),
            ..base.clone()
        },
        PipelineIdentity {
            preprocess_revision: String::new(),
            ..base.clone()
        },
        PipelineIdentity {
            provider: "bge|extra".to_owned(),
            ..base.clone()
        },
        PipelineIdentity {
            model: "bge-m3|extra".to_owned(),
            ..base.clone()
        },
        PipelineIdentity {
            model_revision: "1.0|extra".to_owned(),
            ..base.clone()
        },
        PipelineIdentity {
            preprocess_revision: "chunk-v2|extra".to_owned(),
            ..base.clone()
        },
    ];

    for bad in &invalid_pipelines {
        assert!(pipeline_context(bad, 9).is_none());
    }

    // Even if an envelope commits a crafted context string that matches the
    // unescaped concatenation of a pipe-injected pipeline identity, verify()
    // must fail closed because pipeline_context returns None.
    let key = signing_key(14);
    let content = [0x41u8; 32];
    let payload = b"pipe-injection-payload";
    let injected = PipelineIdentity {
        provider: "bge|bge-m3".to_owned(),
        model: "1.0".to_owned(),
        model_revision: "chunk-v2".to_owned(),
        preprocess_revision: "x".to_owned(),
    };
    let forged_body = build_body(
        &key,
        VECTOR_ARTIFACT_DOMAIN,
        "v1|bge|bge-m3|1.0|chunk-v2|x|9".to_owned(),
        Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        payload,
        HashProfile::RawBlake3_256,
    )?;
    let forged_env = sign_envelope(&key, forged_body, payload)?;
    let forged_artifact = derived_artifact(&forged_env, content, 9, injected)
        .ok_or_else(|| "expected derived artifact for pipe-injection check".to_owned())?;

    let mut verifier = EnvelopeArtifactVerifier::new();
    assert!(verifier.register(forged_env));
    assert!(!verifier.verify(&forged_artifact));
    Ok(())
}

#[test]
fn offline_replay_rejects_cross_pipeline_and_cross_version_envelope_replay() -> TestResult {
    let key = signing_key(15);
    let pipeline_v2 = sample_pipeline();
    let content = [0x51u8; 32];
    let payload = b"vector-payload-lineage-replay";
    let context = pipeline_context(&pipeline_v2, 7)
        .ok_or_else(|| "expected valid pipeline context".to_owned())?;

    let body = build_body(
        &key,
        VECTOR_ARTIFACT_DOMAIN,
        context,
        Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        payload,
        HashProfile::RawBlake3_256,
    )?;
    let env = sign_envelope(&key, body, payload)?;
    let valid_artifact = derived_artifact(&env, content, 7, pipeline_v2.clone())
        .ok_or_else(|| "expected derived artifact".to_owned())?;

    let mut verifier = EnvelopeArtifactVerifier::new();
    assert!(verifier.register(env));
    assert!(verifier.verify(&valid_artifact));

    // Replaying against a newer source version must fail closed.
    let mut wrong_version = valid_artifact.clone();
    wrong_version.source_version = 8;
    assert!(!verifier.verify(&wrong_version));

    // Replaying against a different preprocess_revision must fail closed.
    let mut wrong_pipeline = valid_artifact;
    wrong_pipeline.pipeline = PipelineIdentity {
        preprocess_revision: "chunk-v3".to_owned(),
        ..pipeline_v2
    };
    assert!(!verifier.verify(&wrong_pipeline));
    Ok(())
}

#[test]
fn offline_replay_registration_idempotence_and_cache_eviction_fail_closed() -> TestResult {
    let key = signing_key(16);
    let pipeline = sample_pipeline();
    let content = [0x61u8; 32];
    let payload = b"vector-payload-eviction-check";
    let context = pipeline_context(&pipeline, 1)
        .ok_or_else(|| "expected valid pipeline context".to_owned())?;

    let body = build_body(
        &key,
        VECTOR_ARTIFACT_DOMAIN,
        context,
        Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        payload,
        HashProfile::RawBlake3_256,
    )?;
    let env = sign_envelope(&key, body, payload)?;
    let digest = envelope_digest(&env)
        .ok_or_else(|| "expected canonical envelope digest".to_owned())?;
    let artifact = derived_artifact(&env, content, 1, pipeline)
        .ok_or_else(|| "expected derived artifact".to_owned())?;

    let mut verifier = EnvelopeArtifactVerifier::new();
    assert!(verifier.is_empty());
    assert_eq!(verifier.registered_len(), 0);

    // Duplicate registration is idempotent.
    assert!(verifier.register(env.clone()));
    assert!(verifier.register(env.clone()));
    assert_eq!(verifier.registered_len(), 1);
    assert!(!verifier.is_empty());
    assert!(verifier.contains("embed-service", &digest));
    assert!(verifier.verify(&artifact));

    // Evicting the envelope immediately fails verification closed.
    let removed = verifier.remove("embed-service", &digest);
    assert!(removed.is_some());
    assert!(verifier.is_empty());
    assert!(!verifier.contains("embed-service", &digest));
    assert!(!verifier.verify(&artifact));

    // Re-registering restores verification; clear() fails verification closed.
    assert!(verifier.register(env));
    assert!(verifier.verify(&artifact));
    verifier.clear();
    assert!(verifier.is_empty());
    assert!(!verifier.verify(&artifact));

    // Fabricated digest under genuine signer still fails closed.
    let mut forged_sig = artifact;
    forged_sig.signature = Some(ArtifactSignature {
        signer: "embed-service".to_owned(),
        signature: [0xABu8; 32],
    });
    assert!(!verifier.verify(&forged_sig));
    Ok(())
}

#[test]
fn offline_replay_duplicate_completion_is_idempotent_and_newer_version_replaces_record()
-> TestResult {
    let key = signing_key(17);
    let pipeline = sample_pipeline();
    let content = [0x71u8; 32];

    let payload_v1 = b"vector-bytes-version-1";
    let ctx_v1 = pipeline_context(&pipeline, 1)
        .ok_or_else(|| "expected v1 context".to_owned())?;
    let env_v1 = sign_envelope(
        &key,
        build_body(
            &key,
            VECTOR_ARTIFACT_DOMAIN,
            ctx_v1,
            Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
            payload_v1,
            HashProfile::RawBlake3_256,
        )?,
        payload_v1,
    )?;
    let art_v1 = derived_artifact(&env_v1, content, 1, pipeline.clone())
        .ok_or_else(|| "expected v1 artifact".to_owned())?;

    let (mut consumer, key_v1) = make_claimed_consumer(content, 1, &pipeline)?;
    assert!(consumer.register_envelope(env_v1));
    assert_eq!(consumer.registered_envelope_count(), 1);

    let first = consumer
        .complete(&key_v1, &art_v1)
        .map_err(|err| format!("first completion failed: {err}"))?;
    assert!(first.is_indexed());
    assert_eq!(consumer.queue().vector_count(), 1);

    // Replaying completion for an already-indexed job is idempotent.
    let replay = consumer
        .complete(&key_v1, &art_v1)
        .map_err(|err| format!("replay completion failed: {err}"))?;
    assert!(replay.is_already_indexed());
    assert_eq!(replay.record(), first.record());
    assert_eq!(consumer.queue().vector_count(), 1);

    // Completing source_version = 2 replaces the stored record for (content, pipeline).
    let payload_v2 = b"vector-bytes-version-2-updated";
    let ctx_v2 = pipeline_context(&pipeline, 2)
        .ok_or_else(|| "expected v2 context".to_owned())?;
    let env_v2 = sign_envelope(
        &key,
        build_body(
            &key,
            VECTOR_ARTIFACT_DOMAIN,
            ctx_v2,
            Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
            payload_v2,
            HashProfile::RawBlake3_256,
        )?,
        payload_v2,
    )?;
    let art_v2 = derived_artifact(&env_v2, content, 2, pipeline.clone())
        .ok_or_else(|| "expected v2 artifact".to_owned())?;

    let key_v2 = JobKey {
        content_id: content,
        source_version: 2,
        pipeline: pipeline.clone(),
    };
    consumer
        .queue_mut()
        .enqueue(content, 2, pipeline.clone(), [0xAAu8; 32])
        .map_err(|err| format!("v2 enqueue failed: {err}"))?;
    consumer
        .queue_mut()
        .claim(&key_v2)
        .map_err(|err| format!("v2 claim failed: {err}"))?;
    assert!(consumer.register_envelope(env_v2));
    assert_eq!(consumer.registered_envelope_count(), 2);

    let second = consumer
        .complete(&key_v2, &art_v2)
        .map_err(|err| format!("v2 completion failed: {err}"))?;
    assert!(second.is_indexed());
    assert_eq!(consumer.queue().vector_count(), 1);

    let stored = consumer
        .queue()
        .vector(&content, &pipeline)
        .ok_or_else(|| "expected stored vector record".to_owned())?;
    assert_eq!(stored.source_version, 2);
    assert_eq!(stored.vector_digest, art_v2.vector_digest);
    assert_ne!(stored.vector_digest, art_v1.vector_digest);
    Ok(())
}
