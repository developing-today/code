//! Production [`ArtifactVerifier`] wiring for the vectorization
//! contract (issue #18279; follow-on of #10171) over the shared
//! signed-envelope profile of `id_core::signed_envelope` (summit
//! cross-part identity contract, design
//! `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md`).
//!
//! The contract in [`crate::vector_job`] stays independent of the
//! envelope encoding: a [`DerivedArtifact`] carries its signature in
//! digest form (signer name + 32-byte digest). This module is the
//! envelope owner that fixes that encoding:
//!
//! - The producing embedding service builds a signed-envelope
//!   [`Body`] with `domain = `[`VECTOR_ARTIFACT_DOMAIN`], `context = `
//!   [`pipeline_context`] of the artifact's full pipeline identity
//!   and source version, `subject = ` the content ID under the
//!   subject profile, `suite = ed25519`, and a payload ID committing
//!   the vector payload bytes under the payload's *own* hash
//!   profile, with the exact payload length.
//! - It signs the body with [`Envelope::sign`] — the detached
//!   signature over the domain prefix plus the canonical body — and
//!   the envelope travels to the consumer over the sync plane.
//! - The artifact's digest-form signature is
//!   `{ signer: body.signer_id, signature: envelope_digest(envelope) }`:
//!   a reference digest over the envelope's canonical bytes, never a
//!   re-hash of the payload (payload identity stays under its own
//!   profile, per the design's migration rules).
//! - The consumer registers every envelope it receives
//!   ([`EnvelopeArtifactVerifier::register`]) and completes jobs
//!   through [`VectorArtifactConsumer`]. Verification looks the
//!   envelope up by (signer, digest), runs the shared profile's full
//!   [`Envelope::verify`] — payload against its committed ID and
//!   length under its own profile via [`ProfileDispatch`], Ed25519
//!   signature over the domain-prefixed canonical body — and then
//!   binds the body to the artifact: domain, context (pipeline
//!   identity + source version), subject (content) and payload
//!   digest (vector digest) must match exactly.
//!
//! A legacy-profile artifact — payload committed under
//! `atlas-chunk-sha256-utf8` — verifies under that profile through
//! the same dispatch: it is never silently re-signed and never
//! rehashed under `raw-blake3-256`. An artifact whose envelope is
//! absent, fails verification, or binds different lineage reaches
//! [`VectorJobQueue::complete`] as a `false` verdict and is rejected
//! before indexing. There is no local-origin bypass: an envelope
//! produced on this node goes through the same lookup and full
//! verification as any other.
//!
//! Oracle: **model** — an artifact verifies iff a registered
//! envelope verifies under the shared signed-envelope profile *and*
//! binds exactly the artifact's lineage and vector digest. The
//! tests in `tests/vector_envelope.rs` state each clause directly.

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::Envelope;

use crate::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, IndexOutcome, PipelineIdentity,
    SourceVersion, VectorJobError, VectorJobQueue,
};

/// The signing domain of every vector-artifact envelope body.
pub const VECTOR_ARTIFACT_DOMAIN: &str = "id/vector-artifact/v1";

/// The canonical context text a vector-artifact body commits: the
/// full pipeline identity and the source version, in a fixed field
/// order. Returns `None` when any identity field is empty or carries
/// the `|` separator — such an identity has no canonical context and
/// no envelope can bind it.
#[must_use]
pub fn pipeline_context(
    pipeline: &PipelineIdentity,
    source_version: SourceVersion,
) -> Option<String> {
    let fields = [
        pipeline.provider.as_str(),
        pipeline.model.as_str(),
        pipeline.model_revision.as_str(),
        pipeline.preprocess_revision.as_str(),
    ];
    if fields
        .iter()
        .any(|field| field.is_empty() || field.contains('|'))
    {
        return None;
    }
    Some(format!(
        "v1|{}|{}|{}|{}|{source_version}",
        pipeline.provider, pipeline.model, pipeline.model_revision, pipeline.preprocess_revision
    ))
}

/// The digest-form reference to an envelope: BLAKE3 over its
/// canonical CBOR bytes (body, payload and signature). Returns
/// `None` when the envelope cannot be canonically encoded.
#[must_use]
pub fn envelope_digest(envelope: &Envelope) -> Option<[u8; 32]> {
    envelope
        .canonical_bytes()
        .ok()
        .map(|bytes| *blake3::hash(&bytes).as_bytes())
}

/// Builds the [`DerivedArtifact`] a producer presents at completion
/// time for `envelope`, under the lineage the envelope's body must
/// bind. The vector digest is the envelope's committed payload
/// digest, exactly as signed — never recomputed under another
/// profile.
#[must_use]
pub fn derived_artifact(
    envelope: &Envelope,
    content_id: crate::vector_job::ContentId,
    source_version: SourceVersion,
    pipeline: PipelineIdentity,
) -> Option<DerivedArtifact> {
    Some(DerivedArtifact {
        content_id,
        source_version,
        pipeline,
        vector_digest: *envelope.body.payload_id.content_id().digest(),
        signature: Some(ArtifactSignature {
            signer: envelope.body.signer_id.clone(),
            signature: envelope_digest(envelope)?,
        }),
    })
}

/// The production [`ArtifactVerifier`]: a registry of signed
/// envelopes received from producing services, verified under the
/// shared signed-envelope profile and bound to the presented
/// artifact's lineage.
#[derive(Debug, Clone)]
pub struct EnvelopeArtifactVerifier {
    dispatch: ProfileDispatch,
    subject_profile: HashProfile,
    envelopes: BTreeMap<(String, [u8; 32]), Envelope>,
}

impl Default for EnvelopeArtifactVerifier {
    fn default() -> Self {
        Self::new()
    }
}

impl EnvelopeArtifactVerifier {
    /// A verifier with the default profile dispatch (every admitted
    /// profile, so legacy-profile payloads verify under their own
    /// profile) and the raw-BLAKE3 subject profile.
    #[must_use]
    pub fn new() -> Self {
        Self::with_dispatch(ProfileDispatch::default(), HashProfile::RawBlake3_256)
    }

    /// A verifier with an explicit profile dispatch and subject
    /// profile.
    #[must_use]
    pub fn with_dispatch(dispatch: ProfileDispatch, subject_profile: HashProfile) -> Self {
        Self {
            dispatch,
            subject_profile,
            envelopes: BTreeMap::new(),
        }
    }

    /// Registers an envelope received from a producing service,
    /// keyed by its signer and digest-form reference. Registration
    /// stores the envelope as received; trust is decided only in
    /// [`ArtifactVerifier::verify`]. Returns `false` when the
    /// envelope cannot be canonically encoded and so can never be
    /// referenced by an artifact.
    pub fn register(&mut self, envelope: Envelope) -> bool {
        let Some(digest) = envelope_digest(&envelope) else {
            return false;
        };
        self.envelopes
            .insert((envelope.body.signer_id.clone(), digest), envelope);
        true
    }

    /// The number of registered envelopes.
    #[must_use]
    pub fn registered_len(&self) -> usize {
        self.envelopes.len()
    }

    /// Whether no envelopes are currently registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.envelopes.is_empty()
    }

    /// Whether an envelope for `(signer, digest)` is currently registered.
    #[must_use]
    pub fn contains(&self, signer: &str, digest: &[u8; 32]) -> bool {
        self.envelopes.contains_key(&(signer.to_owned(), *digest))
    }

    /// Removes and returns a registered envelope by `(signer, digest)`, if present.
    pub fn remove(&mut self, signer: &str, digest: &[u8; 32]) -> Option<Envelope> {
        self.envelopes.remove(&(signer.to_owned(), *digest))
    }

    /// Removes all registered envelopes from the verifier cache.
    pub fn clear(&mut self) {
        self.envelopes.clear();
    }

    /// The hash profile used to bind artifact subjects.
    #[must_use]
    pub const fn subject_profile(&self) -> HashProfile {
        self.subject_profile
    }
}

impl ArtifactVerifier for EnvelopeArtifactVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        let Some(signature) = &artifact.signature else {
            return false;
        };
        let Some(envelope) = self
            .envelopes
            .get(&(signature.signer.clone(), signature.signature))
        else {
            return false;
        };
        if envelope.verify(&self.dispatch).is_err() {
            return false;
        }
        let body = &envelope.body;
        body.domain == VECTOR_ARTIFACT_DOMAIN
            && body.signer_id == signature.signer
            && pipeline_context(&artifact.pipeline, artifact.source_version)
                .is_some_and(|context| body.context == context)
            && body.subject == Some(ContentId::new(self.subject_profile, artifact.content_id))
            && *body.payload_id.content_id().digest() == artifact.vector_digest
    }
}

/// The vectorization consumer: a [`VectorJobQueue`] completed only
/// through the production envelope verifier. Envelopes are
/// registered as they arrive from producing services; completion of
/// a job whose artifact's envelope fails verification is rejected
/// before indexing by the queue itself, with no bypass for locally
/// produced artifacts.
#[derive(Debug)]
pub struct VectorArtifactConsumer {
    queue: VectorJobQueue,
    verifier: EnvelopeArtifactVerifier,
}

impl VectorArtifactConsumer {
    /// A consumer over `queue` with the default production verifier.
    #[must_use]
    pub fn new(queue: VectorJobQueue) -> Self {
        Self {
            queue,
            verifier: EnvelopeArtifactVerifier::new(),
        }
    }

    /// The underlying queue.
    #[must_use]
    pub fn queue(&self) -> &VectorJobQueue {
        &self.queue
    }

    /// The underlying queue, mutably (enqueue / claim / fail).
    pub fn queue_mut(&mut self) -> &mut VectorJobQueue {
        &mut self.queue
    }

    /// The underlying envelope verifier.
    #[must_use]
    pub fn verifier(&self) -> &EnvelopeArtifactVerifier {
        &self.verifier
    }

    /// The number of envelopes currently registered in the consumer's verifier.
    #[must_use]
    pub fn registered_envelope_count(&self) -> usize {
        self.verifier.registered_len()
    }

    /// Registers an envelope received from a producing service.
    /// Returns `false` when it cannot be canonically encoded.
    pub fn register_envelope(&mut self, envelope: Envelope) -> bool {
        self.verifier.register(envelope)
    }

    /// Completes a claimed job from a derived artifact, verified
    /// under the production signed-envelope profile.
    ///
    /// # Errors
    ///
    /// As [`VectorJobQueue::complete`] — including
    /// [`VectorJobError::InvalidSignature`] when the artifact's
    /// envelope is absent, fails verification, or binds different
    /// lineage.
    pub fn complete(
        &mut self,
        key: &crate::vector_job::JobKey,
        artifact: &DerivedArtifact,
    ) -> Result<IndexOutcome, VectorJobError> {
        self.queue.complete(key, artifact, &self.verifier)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_context_formats_canonical_v1_and_rejects_invalid_fields() {
        let valid = PipelineIdentity {
            provider: "embed".to_string(),
            model: "mini-v1".to_string(),
            model_revision: "r2".to_string(),
            preprocess_revision: "p1".to_string(),
        };
        assert_eq!(
            pipeline_context(&valid, 7),
            Some("v1|embed|mini-v1|r2|p1|7".to_string())
        );

        let empty_field = PipelineIdentity {
            provider: String::new(),
            ..valid.clone()
        };
        assert_eq!(pipeline_context(&empty_field, 7), None);

        let pipe_field = PipelineIdentity {
            model: "mini|v1".to_string(),
            ..valid
        };
        assert_eq!(pipeline_context(&pipe_field, 7), None);
    }

    #[test]
    fn verifier_cache_helpers_report_empty_state_and_profile() {
        let mut verifier = EnvelopeArtifactVerifier::new();
        assert!(verifier.is_empty());
        assert_eq!(verifier.registered_len(), 0);
        assert_eq!(verifier.subject_profile(), HashProfile::RawBlake3_256);
        assert!(!verifier.contains("signer-a", &[0_u8; 32]));
        assert!(verifier.remove("signer-a", &[0_u8; 32]).is_none());
        verifier.clear();
        assert!(verifier.is_empty());
    }
}
