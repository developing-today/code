//! Production signed-envelope verifier for the vectorization
//! contract (issue #18279; follow-on of #10171).
//!
//! Oracle: **model** — an artifact verifies iff a registered
//! envelope verifies under the shared signed-envelope profile *and*
//! binds exactly the artifact's lineage and vector digest. Each
//! test states one clause: validly signed verifies and indexes;
//! tampered lineage, tampered digest, tampered payload and unknown
//! signer are rejected before indexing; a legacy-profile artifact
//! verifies under its own profile, never rehashed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;

use id_core::id_shape::{ContentId as IdContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact,
    envelope_digest, pipeline_context,
};
use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, IndexOutcome, JobKey, JobPhase,
    PipelineIdentity, VectorJobError, VectorJobQueue,
};

fn pipeline() -> PipelineIdentity {
    PipelineIdentity {
        provider: "bge".to_string(),
        model: "bge-m3".to_string(),
        model_revision: "1.0".to_string(),
        preprocess_revision: "chunk-v2".to_string(),
    }
}

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn body_for(
    key: &SigningKey,
    payload: &[u8],
    profile: HashProfile,
    content: [u8; 32],
    source_version: u64,
) -> Body {
    Body {
        domain: VECTOR_ARTIFACT_DOMAIN.to_string(),
        context: pipeline_context(&pipeline(), source_version).unwrap(),
        subject: Some(IdContentId::new(HashProfile::RawBlake3_256, content)),
        graph: None,
        predecessor: None,
        signer_id: "embed-service".to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(profile, payload).unwrap(),
        payload_length: payload.len() as u64,
    }
}

fn envelope_for(
    payload: &[u8],
    profile: HashProfile,
    content: [u8; 32],
    source_version: u64,
) -> (Envelope, DerivedArtifact) {
    let key = signing_key();
    let envelope = Envelope::sign(
        body_for(&key, payload, profile, content, source_version),
        payload.to_vec(),
        &key,
    )
    .unwrap();
    let artifact = derived_artifact(&envelope, content, source_version, pipeline()).unwrap();
    (envelope, artifact)
}

fn claimed_consumer(content: [u8; 32], source_version: u64) -> (VectorArtifactConsumer, JobKey) {
    let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(2));
    let key = JobKey {
        content_id: content,
        source_version,
        pipeline: pipeline(),
    };
    consumer
        .queue_mut()
        .enqueue(content, source_version, pipeline(), [9u8; 32])
        .unwrap();
    consumer.queue_mut().claim(&key).unwrap();
    (consumer, key)
}

#[test]
fn validly_signed_artifact_verifies_and_indexes() {
    let (envelope, artifact) =
        envelope_for(b"vector bytes v1", HashProfile::RawBlake3_256, [1u8; 32], 7);
    let (mut consumer, key) = claimed_consumer([1u8; 32], 7);
    assert!(consumer.register_envelope(envelope));
    let outcome = consumer.complete(&key, &artifact).unwrap();
    assert!(matches!(outcome, IndexOutcome::Indexed(_)));
    assert_eq!(consumer.queue().vector_count(), 1);
    assert_eq!(consumer.queue().phase(&key), Some(JobPhase::Indexed));
}

#[test]
fn tampered_lineage_and_digest_are_rejected_before_indexing() {
    let (envelope, artifact) =
        envelope_for(b"vector bytes v1", HashProfile::RawBlake3_256, [2u8; 32], 4);
    let (mut consumer, key) = claimed_consumer([2u8; 32], 4);
    assert!(consumer.register_envelope(envelope));

    // Tampered lineage: the artifact names a different source
    // version than the envelope's context commits.
    let mut wrong_version = artifact.clone();
    wrong_version.source_version = 5;
    assert_eq!(
        consumer.complete(&key, &wrong_version),
        Err(VectorJobError::LineageMismatch { key: key.clone() })
    );

    // Tampered vector digest: lineage matches the job, but the
    // digest is not the one the envelope's payload ID commits.
    let mut wrong_digest = artifact.clone();
    wrong_digest.vector_digest[0] ^= 0xff;
    assert_eq!(
        consumer.complete(&key, &wrong_digest),
        Err(VectorJobError::InvalidSignature)
    );

    // Nothing indexed; the job stays claimed for a corrected artifact.
    assert_eq!(consumer.queue().vector_count(), 0);
    assert_eq!(consumer.queue().phase(&key), Some(JobPhase::Claimed));
    assert!(consumer.complete(&key, &artifact).is_ok());
}

#[test]
fn tampered_payload_and_unregistered_envelope_are_rejected() {
    let payload = b"vector bytes v1";
    let (envelope, artifact) = envelope_for(payload, HashProfile::RawBlake3_256, [3u8; 32], 1);

    // Unregistered: the consumer never received this envelope.
    let (mut consumer, key) = claimed_consumer([3u8; 32], 1);
    assert_eq!(
        consumer.complete(&key, &artifact),
        Err(VectorJobError::InvalidSignature)
    );

    // Tampered payload under an otherwise genuine signature: the
    // payload no longer matches the body's committed payload ID.
    let mut tampered = envelope.clone();
    tampered.payload = b"vector bytes v2".to_vec();
    let (mut consumer, key) = claimed_consumer([3u8; 32], 1);
    assert!(consumer.register_envelope(tampered));
    assert_eq!(
        consumer.complete(&key, &artifact),
        Err(VectorJobError::InvalidSignature)
    );
    assert_eq!(consumer.queue().vector_count(), 0);
}

#[test]
fn unsigned_and_unknown_signer_are_rejected() {
    let (envelope, artifact) =
        envelope_for(b"vector bytes v1", HashProfile::RawBlake3_256, [4u8; 32], 2);
    let mut verifier = EnvelopeArtifactVerifier::new();
    assert!(verifier.register(envelope));
    assert!(verifier.verify(&artifact));

    let mut unsigned = artifact.clone();
    unsigned.signature = None;
    assert!(!verifier.verify(&unsigned));

    // An artifact naming an unknown signer, even with the genuine
    // envelope digest, does not verify: the registry is keyed by
    // (signer, digest).
    let mut unknown_signer = artifact.clone();
    unknown_signer.signature = Some(ArtifactSignature {
        signer: "mallory".to_string(),
        signature: envelope_digest(
            &Envelope::sign(
                body_for(
                    &signing_key(),
                    b"vector bytes v1",
                    HashProfile::RawBlake3_256,
                    [4u8; 32],
                    2,
                ),
                b"vector bytes v1".to_vec(),
                &signing_key(),
            )
            .unwrap(),
        )
        .unwrap(),
    });
    assert!(!verifier.verify(&unknown_signer));
}

#[test]
fn legacy_profile_artifact_verifies_under_its_own_profile() {
    // Legacy compatibility vector: the payload is committed under
    // the Atlas chunk SHA-256 UTF-8 profile. It verifies through
    // the production dispatch under that profile; the stored vector
    // digest is the Atlas-profile digest, not a raw-BLAKE3 rehash.
    let payload = b"legacy vector payload, utf-8 text";
    let (envelope, artifact) =
        envelope_for(payload, HashProfile::AtlasChunkSha256Utf8, [5u8; 32], 3);
    let atlas_digest = HashProfile::AtlasChunkSha256Utf8.digest(payload).unwrap();
    assert_eq!(artifact.vector_digest, atlas_digest);
    assert_ne!(artifact.vector_digest, *blake3::hash(payload).as_bytes());

    let (mut consumer, key) = claimed_consumer([5u8; 32], 3);
    assert!(consumer.register_envelope(envelope));
    let outcome = consumer.complete(&key, &artifact).unwrap();
    assert!(matches!(outcome, IndexOutcome::Indexed(_)));
    assert_eq!(consumer.queue().vector_count(), 1);
}

#[test]
fn pipeline_context_rejects_unbindable_identities() {
    let mut bad = pipeline();
    bad.model = "bge|m3".to_string();
    assert!(pipeline_context(&bad, 1).is_none());
    let mut empty = pipeline();
    empty.provider = String::new();
    assert!(pipeline_context(&empty, 1).is_none());
    assert!(pipeline_context(&pipeline(), 1).is_some());
}
