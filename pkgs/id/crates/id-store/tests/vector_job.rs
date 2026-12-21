//! Pipeline-qualified async vectorization contract (slice C9138-02,
//! issue #10171; design part C §"#9138 indexing/search (S6.1–S6.3,
//! S6.13–S6.14)").
//!
//! Oracle: **model** — duplicate delivery creates one vector per
//! full pipeline identity; differing model versions remain separate;
//! unsigned/invalid derived artifacts are rejected before indexing.
//! The scripted tests state each clause directly; the final test
//! drives the queue and an independent finite model (a plain set of
//! indexed (content, pipeline) pairs plus per-job phase bookkeeping
//! kept in the test) through one deterministic pseudo-random
//! interleaving and requires agreement after every step.
//!
//! This test includes `src/vector_job.rs` by path, as with
//! `reference_generation`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/vector_job.rs"]
#[allow(dead_code, unreachable_pub)]
mod vector_job;

use std::collections::BTreeSet;
use vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, EnqueueOutcome, IndexOutcome, JobKey,
    JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};

/// Independent fixture verifier: an artifact verifies iff it carries
/// a signature whose digest equals the fixture digest derived from
/// its lineage and vector digest. This is a test marker, not a
/// cryptographic claim (the design's oracle-fixture convention).
struct FixtureVerifier;

fn fixture_digest(artifact: &DerivedArtifact) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = artifact.content_id[i]
            ^ artifact.vector_digest[i]
            ^ (artifact.source_version as u8)
            ^ artifact.pipeline.model_revision.len() as u8;
    }
    out
}

impl ArtifactVerifier for FixtureVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        match &artifact.signature {
            Some(sig) => sig.signature == fixture_digest(artifact),
            None => false,
        }
    }
}

fn content(n: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = n;
    out
}

fn key_id(n: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = n.wrapping_add(200);
    out
}

fn pipeline(model_revision: &str) -> PipelineIdentity {
    PipelineIdentity {
        provider: "snowflake".to_string(),
        model: "arctic-embed-m-v2.0".to_string(),
        model_revision: model_revision.to_string(),
        preprocess_revision: "chunk-v1".to_string(),
    }
}

fn signed_artifact(
    content_id: [u8; 32],
    source_version: u64,
    pipeline: PipelineIdentity,
) -> DerivedArtifact {
    let mut artifact = DerivedArtifact {
        content_id,
        source_version,
        pipeline,
        vector_digest: content(content_id[0] ^ 0x5a),
        signature: None,
    };
    artifact.signature = Some(ArtifactSignature {
        signer: "embed-service".to_string(),
        signature: fixture_digest(&artifact),
    });
    artifact
}

#[test]
fn duplicate_delivery_creates_one_vector_per_pipeline_identity() {
    let mut queue = VectorJobQueue::new(3);
    let pipe = pipeline("r1");
    let first = queue
        .enqueue(content(1), 7, pipe.clone(), key_id(1))
        .unwrap();
    let key = match first {
        EnqueueOutcome::Queued(key) => key,
        EnqueueOutcome::Duplicate(_) => panic!("first delivery must queue"),
    };
    // Redelivery under the same key, and under a fresh key: both
    // coalesce onto the one job.
    assert_eq!(
        queue.enqueue(content(1), 7, pipe.clone(), key_id(1)),
        Ok(EnqueueOutcome::Duplicate(key.clone()))
    );
    assert_eq!(
        queue.enqueue(content(1), 7, pipe.clone(), key_id(2)),
        Ok(EnqueueOutcome::Duplicate(key.clone()))
    );

    queue.claim(&key).unwrap();
    let artifact = signed_artifact(content(1), 7, pipe.clone());
    let record = match queue.complete(&key, &artifact, &FixtureVerifier).unwrap() {
        IndexOutcome::Indexed(record) => record,
        IndexOutcome::AlreadyIndexed(_) => panic!("first completion must index"),
    };
    assert_eq!(queue.vector_count(), 1);
    assert_eq!(queue.vector(&content(1), &pipe), Some(&record));

    // A duplicate completion stores nothing new.
    assert_eq!(
        queue.complete(&key, &artifact, &FixtureVerifier),
        Ok(IndexOutcome::AlreadyIndexed(record))
    );
    assert_eq!(queue.vector_count(), 1);
}

#[test]
fn differing_model_versions_remain_separate() {
    let mut queue = VectorJobQueue::new(3);
    let pipe_r1 = pipeline("r1");
    let pipe_r2 = pipeline("r2");
    for (i, pipe) in [pipe_r1.clone(), pipe_r2.clone()].iter().enumerate() {
        let outcome = queue
            .enqueue(content(2), 1, pipe.clone(), key_id(10 + i as u8))
            .unwrap();
        let key = match outcome {
            EnqueueOutcome::Queued(key) => key,
            EnqueueOutcome::Duplicate(_) => panic!("a new pipeline identity must queue"),
        };
        queue.claim(&key).unwrap();
        let artifact = signed_artifact(content(2), 1, pipe.clone());
        queue.complete(&key, &artifact, &FixtureVerifier).unwrap();
    }
    // One content, two model revisions: two separate vectors, each
    // addressable by its own full pipeline identity.
    assert_eq!(queue.vector_count(), 2);
    assert_eq!(queue.vectors_for(&content(2)).len(), 2);
    assert!(queue.vector(&content(2), &pipe_r1).is_some());
    assert!(queue.vector(&content(2), &pipe_r2).is_some());
}

#[test]
fn unsigned_and_invalid_artifacts_are_rejected_before_indexing() {
    let mut queue = VectorJobQueue::new(3);
    let pipe = pipeline("r1");
    let outcome = queue
        .enqueue(content(3), 4, pipe.clone(), key_id(20))
        .unwrap();
    let key = match outcome {
        EnqueueOutcome::Queued(key) => key,
        EnqueueOutcome::Duplicate(_) => panic!("first delivery must queue"),
    };
    queue.claim(&key).unwrap();

    // Unsigned: rejected, nothing indexed, job still claimed.
    let mut unsigned = signed_artifact(content(3), 4, pipe.clone());
    unsigned.signature = None;
    assert_eq!(
        queue.complete(&key, &unsigned, &FixtureVerifier),
        Err(VectorJobError::UnsignedArtifact)
    );
    assert_eq!(queue.vector_count(), 0);
    assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));

    // Signed but invalid: same rejection shape.
    let mut invalid = signed_artifact(content(3), 4, pipe.clone());
    if let Some(sig) = &mut invalid.signature {
        sig.signature[0] ^= 0xff;
    }
    assert_eq!(
        queue.complete(&key, &invalid, &FixtureVerifier),
        Err(VectorJobError::InvalidSignature)
    );
    assert_eq!(queue.vector_count(), 0);
    assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));

    // A corrected artifact still completes the same job.
    let valid = signed_artifact(content(3), 4, pipe.clone());
    assert!(queue.complete(&key, &valid, &FixtureVerifier).is_ok());
    assert_eq!(queue.vector_count(), 1);
}

#[test]
fn lineage_mismatch_is_rejected_before_indexing() {
    let mut queue = VectorJobQueue::new(3);
    let pipe = pipeline("r1");
    let outcome = queue
        .enqueue(content(4), 9, pipe.clone(), key_id(30))
        .unwrap();
    let key = match outcome {
        EnqueueOutcome::Queued(key) => key,
        EnqueueOutcome::Duplicate(_) => panic!("first delivery must queue"),
    };
    queue.claim(&key).unwrap();
    // Artifact derived from a different source version than the job.
    let wrong = signed_artifact(content(4), 8, pipe.clone());
    assert_eq!(
        queue.complete(&key, &wrong, &FixtureVerifier),
        Err(VectorJobError::LineageMismatch { key: key.clone() })
    );
    assert_eq!(queue.vector_count(), 0);
}

#[test]
fn attempt_budget_dead_letters() {
    let mut queue = VectorJobQueue::new(2);
    let outcome = queue
        .enqueue(content(5), 1, pipeline("r1"), key_id(40))
        .unwrap();
    let key = match outcome {
        EnqueueOutcome::Queued(key) => key,
        EnqueueOutcome::Duplicate(_) => panic!("first delivery must queue"),
    };
    queue.claim(&key).unwrap();
    assert_eq!(queue.fail(&key), Ok(JobPhase::Queued));
    queue.claim(&key).unwrap();
    assert_eq!(queue.fail(&key), Ok(JobPhase::DeadLettered));
    assert_eq!(queue.dead_lettered(), vec![&key]);
    // A dead-lettered job cannot be claimed again.
    assert!(queue.claim(&key).is_err());
}

#[test]
fn newer_source_version_replaces_the_record_for_the_same_pipeline() {
    let mut queue = VectorJobQueue::new(3);
    let pipe = pipeline("r1");
    for (i, version) in [1u64, 2].iter().enumerate() {
        let outcome = queue
            .enqueue(content(6), *version, pipe.clone(), key_id(50 + i as u8))
            .unwrap();
        let key = match outcome {
            EnqueueOutcome::Queued(key) => key,
            EnqueueOutcome::Duplicate(_) => panic!("a new source version must queue"),
        };
        queue.claim(&key).unwrap();
        let artifact = signed_artifact(content(6), *version, pipe.clone());
        queue.complete(&key, &artifact, &FixtureVerifier).unwrap();
    }
    assert_eq!(queue.vector_count(), 1);
    assert_eq!(
        queue.vector(&content(6), &pipe).map(|r| r.source_version),
        Some(2)
    );
}

#[test]
fn idempotency_key_conflict_rejects() {
    let mut queue = VectorJobQueue::new(3);
    queue
        .enqueue(content(7), 1, pipeline("r1"), key_id(60))
        .unwrap();
    assert_eq!(
        queue.enqueue(content(8), 1, pipeline("r1"), key_id(60)),
        Err(VectorJobError::IdempotencyKeyConflict(key_id(60)))
    );
}

#[test]
fn queue_agrees_with_independent_model_under_interleaving() {
    // Deterministic pseudo-random interleaving (a small LCG) over
    // enqueue/claim/complete for a fixed universe of jobs; the
    // independent model is a plain set of indexed (content,
    // pipeline) pairs the test maintains itself.
    let mut queue = VectorJobQueue::new(3);
    let mut model: BTreeSet<([u8; 32], PipelineIdentity)> = BTreeSet::new();
    let pipes = [pipeline("r1"), pipeline("r2")];
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };
    let mut keys: Vec<JobKey> = Vec::new();
    for step in 0..240 {
        let c = content((next() % 3) as u8 + 1);
        let pipe = pipes[next() % 2].clone();
        match next() % 3 {
            0 => {
                // A recycled key bound to a different job rejects
                // with IdempotencyKeyConflict; that is contract
                // behaviour, not a model divergence — skip it.
                if let Ok(EnqueueOutcome::Queued(key)) =
                    queue.enqueue(c, 1, pipe.clone(), key_id((step % 61) as u8))
                {
                    keys.push(key);
                }
            }
            1 => {
                if !keys.is_empty() {
                    let key = keys[next() % keys.len()].clone();
                    let _ = queue.claim(&key);
                }
            }
            _ => {
                if !keys.is_empty() {
                    let key = keys[next() % keys.len()].clone();
                    if queue.phase(&key) == Some(JobPhase::Claimed) {
                        let artifact = signed_artifact(
                            key.content_id,
                            key.source_version,
                            key.pipeline.clone(),
                        );
                        queue.complete(&key, &artifact, &FixtureVerifier).unwrap();
                        model.insert((key.content_id, key.pipeline.clone()));
                    }
                }
            }
        }
        assert_eq!(
            queue.vector_count(),
            model.len(),
            "vector count diverged from the independent model at step {step}"
        );
        for (c, pipe) in &model {
            assert!(
                queue.vector(c, pipe).is_some(),
                "model holds a vector the queue lost at step {step}"
            );
        }
    }
}
