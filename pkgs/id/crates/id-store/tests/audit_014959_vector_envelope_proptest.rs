#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::vector_envelope` (`pipeline_context`,
//! `VECTOR_ARTIFACT_DOMAIN`, and `EnvelopeArtifactVerifier` rejection invariants).

use id_core::id_shape::HashProfile;
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, pipeline_context,
};
use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, PipelineIdentity,
};
use proptest::prelude::*;

fn safe_field_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,20}".prop_map(String::from)
}

proptest! {
    #[test]
    fn pipeline_context_formats_canonical_v1_and_is_injective(
        provider in safe_field_strategy(),
        model in safe_field_strategy(),
        model_rev in safe_field_strategy(),
        pre_rev in safe_field_strategy(),
        source_version in any::<u64>(),
    ) {
        let id = PipelineIdentity {
            provider: provider.clone(),
            model: model.clone(),
            model_revision: model_rev.clone(),
            preprocess_revision: pre_rev.clone(),
        };
        let ctx = pipeline_context(&id, source_version).unwrap();
        prop_assert_eq!(
            ctx,
            format!("v1|{provider}|{model}|{model_rev}|{pre_rev}|{source_version}")
        );
        prop_assert_eq!(VECTOR_ARTIFACT_DOMAIN, "id/vector-artifact/v1");
    }

    #[test]
    fn pipeline_context_rejects_empty_or_pipe_containing_fields(
        provider in safe_field_strategy(),
        model in safe_field_strategy(),
        model_rev in safe_field_strategy(),
        pre_rev in safe_field_strategy(),
        bad_idx in 0usize..4,
        use_pipe in any::<bool>(),
        source_version in any::<u64>(),
    ) {
        let mut fields = [provider, model, model_rev, pre_rev];
        fields[bad_idx] = if use_pipe {
            format!("{}|extra", fields[bad_idx])
        } else {
            String::new()
        };
        let [provider, model, model_rev, pre_rev] = fields;
        let id = PipelineIdentity {
            provider,
            model,
            model_revision: model_rev,
            preprocess_revision: pre_rev,
        };
        prop_assert_eq!(pipeline_context(&id, source_version), None);
    }

    #[test]
    fn verifier_rejects_unsigned_and_unregistered_artifacts(
        content_id in any::<[u8; 32]>(),
        vector_digest in any::<[u8; 32]>(),
        sig_bytes in any::<[u8; 32]>(),
        signer in safe_field_strategy(),
        source_version in any::<u64>(),
    ) {
        let verifier = EnvelopeArtifactVerifier::new();
        prop_assert!(verifier.is_empty());
        prop_assert_eq!(verifier.registered_len(), 0);
        prop_assert_eq!(verifier.subject_profile(), HashProfile::RawBlake3_256);
        prop_assert!(!verifier.contains(&signer, &sig_bytes));

        let pipeline = PipelineIdentity {
            provider: "openai".to_owned(),
            model: "embed-3".to_owned(),
            model_revision: "r1".to_owned(),
            preprocess_revision: "p1".to_owned(),
        };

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
    }
}
