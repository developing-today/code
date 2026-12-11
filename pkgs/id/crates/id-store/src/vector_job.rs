//! Pipeline-qualified async vectorization contract (slice C9138-02,
//! issue #10171; design part C §"#9138 indexing/search (S6.1–S6.3,
//! S6.13–S6.14)", statements S6.1, S6.2, S6.3, S6.13 and S6.14, over
//! the #9084 content plane and the #9113 identity-profile interface).
//!
//! Accepted content is queued for vectorization asynchronously:
//! ingest never waits for an embedder. A job is qualified by the
//! *full pipeline identity* — provider, model, model revision and
//! preprocessing revision — and by the source version of the content
//! it was accepted at. The queue is idempotent: a duplicate delivery
//! of the same job (same content, source version and pipeline
//! identity, under the same or a redelivered idempotency key) coalesces
//! onto the one job, and completing it stores exactly one vector per
//! full pipeline identity. Differing model versions are differing
//! pipeline identities: their vectors live in separate spaces and
//! never merge, so old vectors stay addressable by pipeline identity
//! while a reindex runs side by side.
//!
//! Vectors are rebuildable projections over validated signed
//! authority, and an independently retained derived artifact is
//! admitted only as a signed service-produced artifact: completion
//! presents a [`DerivedArtifact`] whose lineage (content, source
//! version, pipeline identity) must match the job exactly and whose
//! signature must verify under the caller's [`ArtifactVerifier`].
//! An unsigned artifact, or one whose signature does not verify, is
//! rejected *before* indexing — no vector is stored and the job is
//! left claimed, so a corrected artifact can still complete it. A
//! local origin does not bypass the signature gate.
//!
//! Delivery is at-least-once with a bounded attempt budget: a failed
//! attempt returns the job to the queue until the configured maximum
//! is reached, where the job dead-letters instead of retrying
//! forever (the design's vector-queue max-attempts/DLQ budget).
//!
//! Oracle: **model** — duplicate delivery creates one vector per
//! full pipeline identity; differing model versions remain separate;
//! unsigned/invalid derived artifacts are rejected before indexing.
//! The scripted tests in `tests/vector_job.rs` state each clause
//! directly; the final test drives this queue and an independent
//! finite model through one deterministic pseudo-random interleaving
//! and requires agreement after every step.
//!
//! The crate root declares this module (`pub mod vector_job;`);
//! `tests/vector_job.rs` includes it by path, as with
//! `reference_generation`. It depends only on the standard library:
//! content IDs are the 32-byte IDs the caller has already verified,
//! and signature verification is injected through
//! [`ArtifactVerifier`] so the production wiring (the shared
//! signed-envelope profile) stays with its owner.

use std::collections::BTreeMap;
use std::fmt;

/// A canonical content ID: hashes the exact profile bytes.
pub type ContentId = [u8; 32];

/// The source version of a content, from the #9084 content plane's
/// source-version interface. A new source version is new work: it
/// queues a fresh job even under a pipeline identity that already
/// holds a vector for an older version.
pub type SourceVersion = u64;

/// A job's idempotency key: the delivery identity the producer
/// assigned at ingest. Mutations require one (design API
/// invariants); a redelivery under the same key is the same job.
pub type IdempotencyKey = [u8; 32];

/// The full pipeline identity a vector is qualified by. Every field
/// is part of the identity: two pipelines that differ in any field —
/// including only the model revision — produce vectors in separate
/// spaces that are never merged or compared.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PipelineIdentity {
    /// Embedding provider (e.g. `snowflake`, `bge`, `openai`).
    pub provider: String,
    /// Model name (e.g. `arctic-embed-m-v2.0`).
    pub model: String,
    /// Exact model revision/version. A model bump is a new identity,
    /// never an in-place change to an existing space.
    pub model_revision: String,
    /// Preprocessing revision: chunking/normalization profile
    /// revision applied before embedding.
    pub preprocess_revision: String,
}

/// The identity of one unit of vectorization work: the content, the
/// source version it was accepted at, and the full pipeline identity
/// that must produce its vector.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JobKey {
    /// The content to vectorize.
    pub content_id: ContentId,
    /// The source version the job was accepted at.
    pub source_version: SourceVersion,
    /// The full pipeline identity that must produce the vector.
    pub pipeline: PipelineIdentity,
}

/// The lifecycle phase of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobPhase {
    /// Accepted and waiting for a worker.
    Queued,
    /// Claimed by a worker; an attempt is in flight.
    Claimed,
    /// Completed: the job's vector is stored.
    Indexed,
    /// Attempt budget exhausted: the job is in the dead-letter set
    /// and never retries on its own.
    DeadLettered,
}

/// The outcome of an enqueue: a fresh job, or a duplicate delivery
/// coalesced onto the existing one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnqueueOutcome {
    /// A new job was queued.
    Queued(JobKey),
    /// The delivery duplicated an existing job; no new job was
    /// created. Carries the existing job's key.
    Duplicate(JobKey),
}

/// The outcome of a completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexOutcome {
    /// The artifact verified and its vector was stored.
    Indexed(VectorRecord),
    /// The job had already completed; the stored vector stands and
    /// no second vector was created.
    AlreadyIndexed(VectorRecord),
}

/// A stored vector: the rebuildable projection record, addressable
/// by content and full pipeline identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorRecord {
    /// The content this vector describes.
    pub content_id: ContentId,
    /// The full pipeline identity that produced it. This is the
    /// vector's space: records under different identities are
    /// separate vectors, never one merged record.
    pub pipeline: PipelineIdentity,
    /// The source version the stored vector was produced from. A
    /// completion at a newer source version replaces the record for
    /// the same pipeline identity; the count per identity stays one.
    pub source_version: SourceVersion,
    /// Digest of the vector bytes the artifact carried.
    pub vector_digest: [u8; 32],
}

/// A signature over a derived artifact, as carried by its signed
/// service-produced envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactSignature {
    /// The signing service's key/profile identity.
    pub signer: String,
    /// The detached signature bytes (digest form; the production
    /// profile's exact encoding is the envelope owner's).
    pub signature: [u8; 32],
}

/// A derived vector artifact presented at completion time. Its
/// lineage fields must match the job exactly; its signature must
/// verify before anything is indexed from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedArtifact {
    /// The content the artifact was derived from.
    pub content_id: ContentId,
    /// The source version the artifact was derived from.
    pub source_version: SourceVersion,
    /// The full pipeline identity that produced the artifact.
    pub pipeline: PipelineIdentity,
    /// Digest of the vector bytes.
    pub vector_digest: [u8; 32],
    /// The artifact's signature, or `None` for an unsigned artifact.
    /// Unsigned artifacts are rejected before indexing, always.
    pub signature: Option<ArtifactSignature>,
}

/// Verifies a derived artifact's signature. Injected so this
/// contract stays independent of the envelope profile's encoding:
/// production wires the shared signed-envelope verifier; tests wire
/// an independent fixture verifier.
pub trait ArtifactVerifier {
    /// Returns `true` iff the artifact's signature is present and
    /// valid for its lineage and vector digest.
    fn verify(&self, artifact: &DerivedArtifact) -> bool;
}

/// Why a queue operation rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VectorJobError {
    /// The named job does not exist.
    UnknownJob(JobKey),
    /// The job is not in the phase the step requires.
    WrongPhase {
        /// The job addressed.
        key: JobKey,
        /// The phase found.
        phase: JobPhase,
    },
    /// The idempotency key is already bound to a different job:
    /// keys are never silently rebound.
    IdempotencyKeyConflict(IdempotencyKey),
    /// The artifact's lineage does not match the job: it names a
    /// different content, source version, or pipeline identity than
    /// the job it was presented against.
    LineageMismatch {
        /// The job the artifact was presented against.
        key: JobKey,
    },
    /// The artifact carries no signature. Unsigned derived artifacts
    /// are rejected before indexing.
    UnsignedArtifact,
    /// The artifact's signature did not verify. Invalid derived
    /// artifacts are rejected before indexing.
    InvalidSignature,
}

impl fmt::Display for VectorJobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownJob(_) => write!(f, "unknown vector job"),
            Self::WrongPhase { phase, .. } => {
                write!(f, "vector job is in the wrong phase: {phase:?}")
            }
            Self::IdempotencyKeyConflict(_) => {
                write!(f, "idempotency key already bound to a different job")
            }
            Self::LineageMismatch { .. } => {
                write!(f, "artifact lineage does not match the job")
            }
            Self::UnsignedArtifact => write!(f, "derived artifact is unsigned"),
            Self::InvalidSignature => {
                write!(f, "derived artifact signature did not verify")
            }
        }
    }
}

impl std::error::Error for VectorJobError {}

/// One job's bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Job {
    phase: JobPhase,
    attempts: u32,
    idempotency_key: IdempotencyKey,
}

/// The pipeline-qualified async vectorization queue: the contract
/// authority for embed jobs and their stored vectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorJobQueue {
    max_attempts: u32,
    jobs: BTreeMap<JobKey, Job>,
    keys: BTreeMap<IdempotencyKey, JobKey>,
    vectors: BTreeMap<(ContentId, PipelineIdentity), VectorRecord>,
}

impl VectorJobQueue {
    /// Creates an empty queue with the given attempt budget. A job
    /// whose failed attempts reach the budget dead-letters. A budget
    /// of zero is raised to one: every job gets at least one attempt.
    pub fn new(max_attempts: u32) -> Self {
        Self {
            max_attempts: max_attempts.max(1),
            jobs: BTreeMap::new(),
            keys: BTreeMap::new(),
            vectors: BTreeMap::new(),
        }
    }

    /// Queues accepted content for vectorization under a full
    /// pipeline identity. Ingest-side and non-blocking: this records
    /// the job and returns; no embedding happens here.
    ///
    /// Idempotent: a delivery whose content, source version and
    /// pipeline identity match an existing job — under that job's
    /// idempotency key or any redelivered key — coalesces onto it
    /// and returns [`EnqueueOutcome::Duplicate`]. Presenting an
    /// idempotency key already bound to a *different* job rejects
    /// with [`VectorJobError::IdempotencyKeyConflict`].
    pub fn enqueue(
        &mut self,
        content_id: ContentId,
        source_version: SourceVersion,
        pipeline: PipelineIdentity,
        idempotency_key: IdempotencyKey,
    ) -> Result<EnqueueOutcome, VectorJobError> {
        let key = JobKey {
            content_id,
            source_version,
            pipeline,
        };
        if let Some(bound) = self.keys.get(&idempotency_key) {
            if *bound == key {
                return Ok(EnqueueOutcome::Duplicate(key));
            }
            return Err(VectorJobError::IdempotencyKeyConflict(idempotency_key));
        }
        if self.jobs.contains_key(&key) {
            return Ok(EnqueueOutcome::Duplicate(key));
        }
        self.jobs.insert(
            key.clone(),
            Job {
                phase: JobPhase::Queued,
                attempts: 0,
                idempotency_key,
            },
        );
        self.keys.insert(idempotency_key, key.clone());
        Ok(EnqueueOutcome::Queued(key))
    }

    /// Claims a queued job for a worker and counts the attempt. A
    /// claimed or finished job cannot be claimed again.
    pub fn claim(&mut self, key: &JobKey) -> Result<(), VectorJobError> {
        let job = self
            .jobs
            .get_mut(key)
            .ok_or_else(|| VectorJobError::UnknownJob(key.clone()))?;
        if job.phase != JobPhase::Queued {
            return Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase: job.phase,
            });
        }
        job.phase = JobPhase::Claimed;
        job.attempts += 1;
        Ok(())
    }

    /// Records a failed attempt: the job returns to the queue, or
    /// dead-letters once its attempt budget is exhausted.
    pub fn fail(&mut self, key: &JobKey) -> Result<JobPhase, VectorJobError> {
        let job = self
            .jobs
            .get_mut(key)
            .ok_or_else(|| VectorJobError::UnknownJob(key.clone()))?;
        if job.phase != JobPhase::Claimed {
            return Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase: job.phase,
            });
        }
        job.phase = if job.attempts >= self.max_attempts {
            JobPhase::DeadLettered
        } else {
            JobPhase::Queued
        };
        Ok(job.phase)
    }

    /// Completes a claimed job from a derived artifact. The
    /// artifact's lineage must match the job exactly and its
    /// signature must verify under `verifier`; an unsigned or
    /// invalid artifact is rejected before indexing — no vector is
    /// stored and the job stays claimed, so a corrected artifact can
    /// still complete it.
    ///
    /// On success exactly one vector exists per full pipeline
    /// identity: completing an already-indexed job reports
    /// [`IndexOutcome::AlreadyIndexed`] and stores nothing new, and
    /// a completion at a newer source version replaces the record
    /// for the same pipeline identity rather than adding a second.
    pub fn complete(
        &mut self,
        key: &JobKey,
        artifact: &DerivedArtifact,
        verifier: &dyn ArtifactVerifier,
    ) -> Result<IndexOutcome, VectorJobError> {
        let phase = self
            .jobs
            .get(key)
            .ok_or_else(|| VectorJobError::UnknownJob(key.clone()))?
            .phase;
        if phase == JobPhase::Indexed {
            let record = self
                .vectors
                .get(&(key.content_id, key.pipeline.clone()))
                .cloned()
                .ok_or_else(|| VectorJobError::UnknownJob(key.clone()))?;
            return Ok(IndexOutcome::AlreadyIndexed(record));
        }
        if phase != JobPhase::Claimed {
            return Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase,
            });
        }
        if artifact.content_id != key.content_id
            || artifact.source_version != key.source_version
            || artifact.pipeline != key.pipeline
        {
            return Err(VectorJobError::LineageMismatch { key: key.clone() });
        }
        if artifact.signature.is_none() {
            return Err(VectorJobError::UnsignedArtifact);
        }
        if !verifier.verify(artifact) {
            return Err(VectorJobError::InvalidSignature);
        }
        let record = VectorRecord {
            content_id: key.content_id,
            pipeline: key.pipeline.clone(),
            source_version: key.source_version,
            vector_digest: artifact.vector_digest,
        };
        self.vectors
            .insert((key.content_id, key.pipeline.clone()), record.clone());
        if let Some(job) = self.jobs.get_mut(key) {
            job.phase = JobPhase::Indexed;
        }
        Ok(IndexOutcome::Indexed(record))
    }

    /// The phase of a job, if it exists.
    pub fn phase(&self, key: &JobKey) -> Option<JobPhase> {
        self.jobs.get(key).map(|job| job.phase)
    }

    /// The attempts a job has consumed, if it exists.
    pub fn attempts(&self, key: &JobKey) -> Option<u32> {
        self.jobs.get(key).map(|job| job.attempts)
    }

    /// The stored vector for a content under one full pipeline
    /// identity, if one has been indexed.
    pub fn vector(
        &self,
        content_id: &ContentId,
        pipeline: &PipelineIdentity,
    ) -> Option<&VectorRecord> {
        self.vectors.get(&(*content_id, pipeline.clone()))
    }

    /// Every stored vector for a content, one per full pipeline
    /// identity, ordered by pipeline identity.
    pub fn vectors_for(&self, content_id: &ContentId) -> Vec<&VectorRecord> {
        self.vectors
            .values()
            .filter(|record| record.content_id == *content_id)
            .collect()
    }

    /// The number of stored vectors: exactly one per (content, full
    /// pipeline identity) pair ever indexed.
    pub fn vector_count(&self) -> usize {
        self.vectors.len()
    }

    /// The dead-lettered jobs, in key order.
    pub fn dead_lettered(&self) -> Vec<&JobKey> {
        self.jobs
            .iter()
            .filter(|(_, job)| job.phase == JobPhase::DeadLettered)
            .map(|(key, _)| key)
            .collect()
    }
}
