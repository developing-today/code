#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::vector_envelope` (run 035952).
//!
//! Covers canonical `pipeline_context` formatting, separator/empty-field
//! rejection, injectivity over valid `(PipelineIdentity, SourceVersion)` pairs,
//! verifier empty-cache / unsigned-artifact / unregistered-signature rejection,
//! and subject-profile configuration.

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, pipeline_context,
};
use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, PipelineIdentity,
};
use proptest::prelude::*;

fn valid_segment() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-zA-Z0-9._:/-]{1,24}").unwrap()
}

fn arb_valid_pipeline() -> impl Strategy<Value = PipelineIdentity> {
    (
        valid_segment(),
        valid_segment(),
        valid_segment(),
        valid_segment(),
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
    fn pipeline_context_formats_canonical_v1_and_splits_into_six_fields(
        pipeline in arb_valid_pipeline(),
        source_version in any::<u64>(),
    ) {
        let ctx = pipeline_context(&pipeline, source_version).unwrap();
        let parts: Vec<&str> = ctx.split('|').collect();
        prop_assert_eq!(parts.len(), 6);
        prop_assert_eq!(parts[0], "v1");
        prop_assert_eq!(parts[1], pipeline.provider.as_str());
        prop_assert_eq!(parts[2], pipeline.model.as_str());
        prop_assert_eq!(parts[3], pipeline.model_revision.as_str());
        prop_assert_eq!(parts[4], pipeline.preprocess_revision.as_str());
        let source_version_str = source_version.to_string();
        prop_assert_eq!(parts[5], source_version_str.as_str());
    }

    #[test]
    fn pipeline_context_is_injective_over_valid_identities(
        p1 in arb_valid_pipeline(),
        v1 in any::<u64>(),
        p2 in arb_valid_pipeline(),
        v2 in any::<u64>(),
    ) {
        let c1 = pipeline_context(&p1, v1).unwrap();
        let c2 = pipeline_context(&p2, v2).unwrap();
        prop_assert_eq!(c1 == c2, (p1 == p2) && (v1 == v2));
    }

    #[test]
    fn pipeline_context_rejects_any_empty_or_pipe_containing_field(
        base in arb_valid_pipeline(),
        source_version in any::<u64>(),
        field_idx in 0u8..4u8,
        use_pipe in any::<bool>(),
        prefix in valid_segment(),
        suffix in valid_segment(),
    ) {
        let bad_val = if use_pipe {
            format!("{prefix}|{suffix}")
        } else {
            String::new()
        };
        let mut mutated = base;
        match field_idx {
            0 => mutated.provider = bad_val,
            1 => mutated.model = bad_val,
            2 => mutated.model_revision = bad_val,
            _ => mutated.preprocess_revision = bad_val,
        }
        prop_assert_eq!(pipeline_context(&mutated, source_version), None);
    }

    #[test]
    fn empty_verifier_rejects_unsigned_and_unregistered_artifacts(
        pipeline in arb_valid_pipeline(),
        content_id in any::<[u8; 32]>(),
        vector_digest in any::<[u8; 32]>(),
        source_version in any::<u64>(),
        signer in valid_segment(),
        sig_bytes in any::<[u8; 32]>(),
    ) {
        let mut verifier = EnvelopeArtifactVerifier::new();
        prop_assert_eq!(VECTOR_ARTIFACT_DOMAIN, "id/vector-artifact/v1");
        prop_assert!(verifier.is_empty());
        prop_assert_eq!(verifier.registered_len(), 0);
        prop_assert_eq!(verifier.subject_profile(), HashProfile::RawBlake3_256);
        prop_assert!(!verifier.contains(&signer, &sig_bytes));
        prop_assert!(verifier.remove(&signer, &sig_bytes).is_none());

        let unsigned = DerivedArtifact {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
            vector_digest,
            signature: None,
        };
        prop_assert!(!verifier.verify(&unsigned));

        let unregistered = DerivedArtifact {
            content_id,
            source_version,
            pipeline,
            vector_digest,
            signature: Some(ArtifactSignature {
                signer,
                signature: sig_bytes,
            }),
        };
        prop_assert!(!verifier.verify(&unregistered));

        verifier.clear();
        prop_assert!(verifier.is_empty());
    }

    #[test]
    fn with_dispatch_preserves_subject_profile_and_rejects_unregistered(
        pipeline in arb_valid_pipeline(),
        content_id in any::<[u8; 32]>(),
        vector_digest in any::<[u8; 32]>(),
        source_version in any::<u64>(),
    ) {
        let verifier = EnvelopeArtifactVerifier::with_dispatch(
            ProfileDispatch::default(),
            HashProfile::RawBlake3_256,
        );
        prop_assert_eq!(verifier.subject_profile(), HashProfile::RawBlake3_256);
        prop_assert!(verifier.is_empty());

        let artifact = DerivedArtifact {
            content_id,
            source_version,
            pipeline,
            vector_digest,
            signature: None,
        };
        prop_assert!(!verifier.verify(&artifact));
    }
}
