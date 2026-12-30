//! Pass-4 property-based audit tests for `id_store::vector_envelope` (Refs #18279, Refs #10171).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId as IdContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{
    ArtifactVerifier, IndexOutcome, JobKey, PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

fn valid_pipeline(provider: String, model: String, rev: String, prep: String) -> PipelineIdentity {
    PipelineIdentity {
        provider,
        model,
        model_revision: rev,
        preprocess_revision: prep,
    }
}

fn sign_vector_envelope(
    key: &SigningKey,
    signer_id: &str,
    pipeline: &PipelineIdentity,
    source_version: u64,
    content: [u8; 32],
    payload: &[u8],
) -> Envelope {
    let body = Body {
        domain: VECTOR_ARTIFACT_DOMAIN.to_owned(),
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `pipeline_context` formats canonically iff all 4 fields are non-empty and contain no `|`.
    #[test]
    fn pipeline_context_rejects_empty_or_pipe_and_formats_canonically(
        provider in "[a-z0-9_-]{1,12}",
        model in "[a-z0-9_-]{1,12}",
        rev in "[a-z0-9._-]{1,12}",
        prep in "[a-z0-9._-]{1,12}",
        version in any::<u64>(),
    ) {
        let p = valid_pipeline(provider.clone(), model.clone(), rev.clone(), prep.clone());
        let ctx = pipeline_context(&p, version).unwrap();
        prop_assert_eq!(ctx, format!("v1|{provider}|{model}|{rev}|{prep}|{version}"));

        // Pipe injection in any field returns None.
        let mut bad_pipe = p.clone();
        bad_pipe.model = format!("{model}|injected");
        prop_assert_eq!(pipeline_context(&bad_pipe, version), None);

        // Empty field returns None.
        let mut bad_empty = p;
        bad_empty.preprocess_revision.clear();
        prop_assert_eq!(pipeline_context(&bad_empty, version), None);
    }

    /// Valid signed envelopes verify iff registered and untampered; mutating lineage
    /// (`source_version`, `content_id`, `vector_digest`, or `signer`) or unregistering
    /// causes `verify()` to return `false`.
    #[test]
    fn verifier_binds_exact_lineage_and_cache_lifecycle(
        key_seed in 1u8..200u8,
        content_byte in any::<u8>(),
        source_version in 0u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let content = [content_byte; 32];
        let pipeline = valid_pipeline(
            "embed".to_owned(),
            "bge-m3".to_owned(),
            "r1".to_owned(),
            "p1".to_owned(),
        );
        let env = sign_vector_envelope(&key, "svc-a", &pipeline, source_version, content, &payload);
        let digest = envelope_digest(&env).unwrap();
        let artifact = derived_artifact(&env, content, source_version, pipeline.clone()).unwrap();

        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.is_empty());
        // Unregistered artifact must fail closed.
        prop_assert!(!verifier.verify(&artifact));

        prop_assert!(verifier.register(env));
        prop_assert_eq!(verifier.registered_len(), 1);
        prop_assert!(verifier.contains("svc-a", &digest));
        prop_assert!(verifier.verify(&artifact));

        // Mutating source_version fails binding.
        let mut wrong_ver = artifact.clone();
        wrong_ver.source_version = source_version.wrapping_add(1);
        prop_assert!(!verifier.verify(&wrong_ver));

        // Mutating content_id fails binding.
        let mut wrong_content = artifact.clone();
        wrong_content.content_id[0] ^= 0xff;
        prop_assert!(!verifier.verify(&wrong_content));

        // Mutating vector_digest fails binding.
        let mut wrong_digest = artifact.clone();
        wrong_digest.vector_digest[0] ^= 0x01;
        prop_assert!(!verifier.verify(&wrong_digest));

        // Removing the envelope causes verification to fail closed again.
        prop_assert!(verifier.remove("svc-a", &digest).is_some());
        prop_assert!(verifier.is_empty());
        prop_assert!(!verifier.verify(&artifact));
    }

    /// `VectorArtifactConsumer::complete` rejects unregistered artifacts with
    /// `VectorJobError::InvalidSignature` and indexes registered valid artifacts.
    #[test]
    fn consumer_rejects_unregistered_and_indexes_valid_envelope(
        key_seed in 1u8..200u8,
        content_byte in any::<u8>(),
        source_version in 1u64..1_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..96),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let content = [content_byte; 32];
        let pipeline = valid_pipeline(
            "prov".to_owned(),
            "mod".to_owned(),
            "v1".to_owned(),
            "pre1".to_owned(),
        );
        let env = sign_vector_envelope(&key, "svc-b", &pipeline, source_version, content, &payload);
        let artifact = derived_artifact(&env, content, source_version, pipeline.clone()).unwrap();
        let job_key = JobKey {
            content_id: content,
            source_version,
            pipeline: pipeline.clone(),
        };

        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
        consumer
            .queue_mut()
            .enqueue(content, source_version, pipeline, [3u8; 32])
            .unwrap();
        consumer.queue_mut().claim(&job_key).unwrap();

        // Rejects before envelope registration.
        prop_assert!(matches!(
            consumer.complete(&job_key, &artifact),
            Err(VectorJobError::InvalidSignature)
        ), "expected the asserted variant");

        // Registering allows completion to succeed.
        prop_assert!(consumer.register_envelope(env));
        prop_assert_eq!(consumer.registered_envelope_count(), 1);
        let outcome = consumer.complete(&job_key, &artifact).unwrap();
        prop_assert!(matches!(outcome, IndexOutcome::Indexed { .. }), "expected the asserted variant");
    }
}
