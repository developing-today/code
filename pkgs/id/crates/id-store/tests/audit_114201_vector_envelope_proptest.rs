#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::vector_envelope`
//! (`pkgs/id/crates/id-store/src/vector_envelope.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T11:42:01Z,
//! local=2026-12-26T05:42:01-06:00.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId as IdContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{
    ArtifactVerifier, IndexOutcome, JobKey, JobPhase, PipelineIdentity, VectorJobQueue,
};
use proptest::prelude::*;

fn arb_ident_field() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn arb_pipeline() -> impl Strategy<Value = PipelineIdentity> {
    (
        arb_ident_field(),
        arb_ident_field(),
        arb_ident_field(),
        arb_ident_field(),
    )
        .prop_map(
            |(provider, model, model_revision, preprocess_revision)| PipelineIdentity {
                provider,
                model,
                model_revision,
                preprocess_revision,
            },
        )
}

fn sign_vector_envelope(
    key: &SigningKey,
    signer_id: &str,
    domain: &str,
    pipeline: &PipelineIdentity,
    content: [u8; 32],
    source_version: u64,
    payload: &[u8],
) -> Envelope {
    let body = Body {
        domain: domain.to_owned(),
        context: pipeline_context(pipeline, source_version).unwrap(),
        subject: Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), key).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_pipeline_context_canonical_format_and_invalid_field_rejection(
        pipeline in arb_pipeline(),
        source_version in any::<u64>(),
        bad_idx in 0usize..4,
        use_pipe in any::<bool>(),
    ) {
        let ctx = pipeline_context(&pipeline, source_version).unwrap();
        let parts: Vec<&str> = ctx.split('|').collect();
        prop_assert_eq!(parts.len(), 6);
        prop_assert_eq!(parts[0], "v1");
        prop_assert_eq!(parts[1], pipeline.provider.as_str());
        prop_assert_eq!(parts[2], pipeline.model.as_str());
        prop_assert_eq!(parts[3], pipeline.model_revision.as_str());
        prop_assert_eq!(parts[4], pipeline.preprocess_revision.as_str());
        prop_assert_eq!(parts[5], source_version.to_string());

        let mut broken = pipeline;
        let bad_val = if use_pipe { "bad|val".to_owned() } else { String::new() };
        match bad_idx {
            0 => broken.provider = bad_val,
            1 => broken.model = bad_val,
            2 => broken.model_revision = bad_val,
            _ => broken.preprocess_revision = bad_val,
        }
        prop_assert_eq!(pipeline_context(&broken, source_version), None);
    }

    #[test]
    fn prop_verifier_registry_lifecycle_invariants(
        pipeline in arb_pipeline(),
        content in prop::array::uniform32(any::<u8>()),
        source_version in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        seed in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let env = sign_vector_envelope(
            &key,
            "embed-svc",
            VECTOR_ARTIFACT_DOMAIN,
            &pipeline,
            content,
            source_version,
            &payload,
        );
        let digest = envelope_digest(&env).unwrap();

        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.is_empty());
        prop_assert_eq!(verifier.registered_len(), 0);
        prop_assert!(!verifier.contains("embed-svc", &digest));

        prop_assert!(verifier.register(env.clone()));
        prop_assert!(!verifier.is_empty());
        prop_assert_eq!(verifier.registered_len(), 1);
        prop_assert!(verifier.contains("embed-svc", &digest));

        // Re-registering the same envelope is idempotent on count.
        prop_assert!(verifier.register(env.clone()));
        prop_assert_eq!(verifier.registered_len(), 1);

        let removed = verifier.remove("embed-svc", &digest);
        prop_assert!(removed.is_some());
        prop_assert!(verifier.is_empty());
        prop_assert!(!verifier.contains("embed-svc", &digest));

        prop_assert!(verifier.register(env));
        verifier.clear();
        prop_assert!(verifier.is_empty());
    }

    #[test]
    fn prop_signed_artifact_verifies_indexes_and_rejects_binding_tamper(
        pipeline in arb_pipeline(),
        content in prop::array::uniform32(any::<u8>()),
        source_version in 0u64..u64::MAX,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        seed in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let env = sign_vector_envelope(
            &key,
            "embed-svc",
            VECTOR_ARTIFACT_DOMAIN,
            &pipeline,
            content,
            source_version,
            &payload,
        );
        let artifact = derived_artifact(&env, content, source_version, pipeline.clone()).unwrap();

        // Untampered artifact verifies and indexes through VectorArtifactConsumer.
        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
        let job_key = JobKey {
            content_id: content,
            source_version,
            pipeline: pipeline.clone(),
        };
        consumer
            .queue_mut()
            .enqueue(content, source_version, pipeline.clone(), [1u8; 32])
            .unwrap();
        consumer.queue_mut().claim(&job_key).unwrap();
        prop_assert!(consumer.register_envelope(env.clone()));
        prop_assert_eq!(consumer.registered_envelope_count(), 1);
        prop_assert!(consumer.verifier().verify(&artifact));

        let outcome = consumer.complete(&job_key, &artifact).unwrap();
        prop_assert!(matches!(outcome, IndexOutcome::Indexed(_)));
        prop_assert_eq!(consumer.queue().phase(&job_key), Some(JobPhase::Indexed));

        // Missing signature -> false
        let mut no_sig = artifact.clone();
        no_sig.signature = None;
        prop_assert!(!consumer.verifier().verify(&no_sig));

        // Tampered vector_digest -> false
        let mut bad_vec = artifact.clone();
        bad_vec.vector_digest[0] ^= 0xff;
        prop_assert!(!consumer.verifier().verify(&bad_vec));

        // Tampered content_id -> false
        let mut bad_cid = artifact.clone();
        bad_cid.content_id[0] ^= 0xff;
        prop_assert!(!consumer.verifier().verify(&bad_cid));

        // Tampered source_version -> false
        let mut bad_ver = artifact.clone();
        bad_ver.source_version = source_version.wrapping_add(1);
        prop_assert!(!consumer.verifier().verify(&bad_ver));

        // Wrong domain envelope -> false even when registered
        let wrong_domain_env = sign_vector_envelope(
            &key,
            "embed-svc",
            "id/other-domain/v1",
            &pipeline,
            content,
            source_version,
            &payload,
        );
        let wrong_domain_art =
            derived_artifact(&wrong_domain_env, content, source_version, pipeline).unwrap();
        let mut v2 = EnvelopeArtifactVerifier::new();
        prop_assert!(v2.register(wrong_domain_env));
        prop_assert!(!v2.verify(&wrong_domain_art));
    }
}
