#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::vector_envelope` (run 064345).
//!
//! Covers:
//! - `pipeline_context` formatting, injectivity, and empty/`|` rejection
//! - `EnvelopeArtifactVerifier` registration, lookup, removal, clearing, and full signature+lineage verification
//! - Fail-closed rejection on mutated content ID, source version, pipeline, vector digest, missing signature, or unregistered envelope

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId as IdContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{
    ArtifactVerifier, IndexOutcome, JobKey, PipelineIdentity, VectorJobQueue,
};
use proptest::prelude::*;

fn clean_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn make_pipeline(
    provider: String,
    model: String,
    model_rev: String,
    pre_rev: String,
) -> PipelineIdentity {
    PipelineIdentity {
        provider,
        model,
        model_revision: model_rev,
        preprocess_revision: pre_rev,
    }
}

fn signed_envelope_and_artifact(
    key_seed: [u8; 32],
    payload: &[u8],
    content_id: [u8; 32],
    source_version: u64,
    pipeline: &PipelineIdentity,
) -> (Envelope, id_store::vector_job::DerivedArtifact) {
    let key = SigningKey::from_bytes(&key_seed);
    let body = Body {
        domain: VECTOR_ARTIFACT_DOMAIN.to_owned(),
        context: pipeline_context(pipeline, source_version).unwrap(),
        subject: Some(IdContentId::new(HashProfile::RawBlake3_256, content_id)),
        graph: None,
        predecessor: None,
        signer_id: "embed-svc".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: u64::try_from(payload.len()).unwrap(),
    };
    let envelope = Envelope::sign(body, payload.to_vec(), &key).unwrap();
    let artifact =
        derived_artifact(&envelope, content_id, source_version, pipeline.clone()).unwrap();
    (envelope, artifact)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn pipeline_context_formats_injectively_and_rejects_empty_or_pipes(
        p1 in clean_segment(),
        m1 in clean_segment(),
        r1 in clean_segment(),
        pr1 in clean_segment(),
        v1 in any::<u64>(),
        v2 in any::<u64>(),
    ) {
        let pipe = make_pipeline(p1.clone(), m1.clone(), r1.clone(), pr1.clone());
        let ctx1 = pipeline_context(&pipe, v1).unwrap();
        prop_assert_eq!(ctx1.clone(), format!("v1|{p1}|{m1}|{r1}|{pr1}|{v1}"));

        if v1 != v2 {
            prop_assert_ne!(ctx1, pipeline_context(&pipe, v2).unwrap());
        }

        let empty_provider = make_pipeline(String::new(), m1.clone(), r1.clone(), pr1.clone());
        prop_assert!(pipeline_context(&empty_provider, v1).is_none());

        let piped_model = make_pipeline(p1, format!("{m1}|bad"), r1, pr1);
        prop_assert!(pipeline_context(&piped_model, v1).is_none());
    }

    #[test]
    fn valid_envelope_verifies_manages_cache_and_completes_consumer_job(
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        content_id in any::<[u8; 32]>(),
        source_version in any::<u64>(),
        idem_key in any::<[u8; 32]>(),
    ) {
        let pipe = make_pipeline(
            "bge".to_owned(),
            "bge-m3".to_owned(),
            "1.0".to_owned(),
            "chunk-v1".to_owned(),
        );
        let (envelope, artifact) =
            signed_envelope_and_artifact(key_seed, &payload, content_id, source_version, &pipe);
        let digest = envelope_digest(&envelope).unwrap();

        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.is_empty());
        prop_assert_eq!(verifier.subject_profile(), HashProfile::RawBlake3_256);
        prop_assert!(!verifier.verify(&artifact));

        prop_assert!(verifier.register(envelope.clone()));
        prop_assert_eq!(verifier.registered_len(), 1);
        prop_assert!(verifier.contains("embed-svc", &digest));
        prop_assert!(verifier.verify(&artifact));

        // Removal and clear drop trust immediately.
        prop_assert!(verifier.remove("embed-svc", &digest).is_some());
        prop_assert!(!verifier.verify(&artifact));
        prop_assert!(verifier.register(envelope.clone()));
        verifier.clear();
        prop_assert!(verifier.is_empty());

        // End-to-end VectorArtifactConsumer completion.
        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
        let job_key = JobKey {
            content_id,
            source_version,
            pipeline: pipe,
        };
        consumer
            .queue_mut()
            .enqueue(content_id, source_version, job_key.pipeline.clone(), idem_key)
            .unwrap();
        consumer.queue_mut().claim(&job_key).unwrap();
        prop_assert!(consumer.register_envelope(envelope));
        prop_assert_eq!(consumer.registered_envelope_count(), 1);
        let outcome = consumer.complete(&job_key, &artifact).unwrap();
        let matched = matches!(outcome, IndexOutcome::Indexed(_));
        prop_assert!(matched);
    }

    #[test]
    fn mismatched_lineage_digest_or_missing_signature_fails_verification(
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        content_id in any::<[u8; 32]>(),
        source_version in any::<u64>(),
    ) {
        let pipe = make_pipeline(
            "bge".to_owned(),
            "bge-m3".to_owned(),
            "1.0".to_owned(),
            "chunk-v1".to_owned(),
        );
        let (envelope, artifact) =
            signed_envelope_and_artifact(key_seed, &payload, content_id, source_version, &pipe);

        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.register(envelope));
        prop_assert!(verifier.verify(&artifact));

        // Mutated content_id
        let mut bad_content = artifact.clone();
        bad_content.content_id[0] ^= 0xFF;
        prop_assert!(!verifier.verify(&bad_content));

        // Mutated source_version
        let mut bad_ver = artifact.clone();
        bad_ver.source_version = source_version.wrapping_add(1);
        prop_assert!(!verifier.verify(&bad_ver));

        // Mutated vector_digest
        let mut bad_digest = artifact.clone();
        bad_digest.vector_digest[0] ^= 0xFF;
        prop_assert!(!verifier.verify(&bad_digest));

        // Mutated pipeline
        let mut bad_pipe = artifact.clone();
        bad_pipe.pipeline.model = "other-model".to_owned();
        prop_assert!(!verifier.verify(&bad_pipe));

        // Missing signature
        let mut no_sig = artifact;
        no_sig.signature = None;
        prop_assert!(!verifier.verify(&no_sig));
    }
}
