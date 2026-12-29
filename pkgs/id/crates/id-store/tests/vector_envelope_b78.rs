//! Integration contract tests for `id_store::vector_envelope` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{PipelineIdentity, VectorJobQueue};

#[test]
fn pipeline_context_and_verifier_registration_contract() {
    assert_eq!(VECTOR_ARTIFACT_DOMAIN, "id/vector-artifact/v1");

    let pipe = PipelineIdentity {
        provider: String::from("bge"),
        model: String::from("bge-m3"),
        model_revision: String::from("1.0"),
        preprocess_revision: String::from("chunk-v1"),
    };
    let ctx1 = pipeline_context(&pipe, 1).unwrap();
    let ctx2 = pipeline_context(&pipe, 1).unwrap();
    let ctx_v2 = pipeline_context(&pipe, 2).unwrap();
    assert_eq!(ctx1, ctx2);
    assert_ne!(ctx1, ctx_v2);

    let key = SigningKey::from_bytes(&[0x31u8; 32]);
    let payload = b"vector-bytes-b78";
    let body = Body {
        domain: VECTOR_ARTIFACT_DOMAIN.to_owned(),
        context: ctx1,
        subject: Some(ContentId::new(HashProfile::RawBlake3_256, [0x44u8; 32])),
        graph: None,
        predecessor: None,
        signer_id: String::from("embed-b78"),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let env = Envelope::sign(body, payload.to_vec(), &key).unwrap();
    assert!(envelope_digest(&env).is_some());

    let art = derived_artifact(&env, [0x44u8; 32], 1, pipe).unwrap();
    assert_eq!(art.content_id, [0x44u8; 32]);

    let mut verifier = EnvelopeArtifactVerifier::new();
    assert_eq!(verifier.registered_len(), 0);
    assert!(verifier.register(env.clone()));
    assert_eq!(verifier.registered_len(), 1);

    let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(3));
    assert!(consumer.register_envelope(env));
    assert!(format!("{:?}", consumer.queue()).contains("VectorJobQueue"));
}
