#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based audit tests for `id_store::vector_job`.
//!
//! Producer batch: `id-store-audit-vector-job-20261229-094532-v1` (Refs #10171).

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, EnqueueOutcome,
    IdempotencyKey, IndexOutcome, JobKey, JobPhase, PipelineIdentity, VectorJobError,
    VectorJobQueue,
};
use proptest::prelude::*;

struct FixedVerifier {
    expected_signer: String,
    expected_sig_byte: u8,
}

impl ArtifactVerifier for FixedVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        match &artifact.signature {
            Some(sig) => {
                sig.signer == self.expected_signer && sig.signature == [self.expected_sig_byte; 32]
            }
            None => false,
        }
    }
}

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    any::<u8>().prop_map(|b| [b; 32])
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,12}"
}

fn arb_pipeline() -> impl Strategy<Value = PipelineIdentity> {
    (arb_label(), arb_label(), arb_label(), arb_label()).prop_map(
        |(provider, model, model_revision, preprocess_revision)| PipelineIdentity {
            provider,
            model,
            model_revision,
            preprocess_revision,
        },
    )
}

fn make_signed_artifact(
    key: &JobKey,
    vector_digest: [u8; 32],
    signer: &str,
    sig_byte: u8,
) -> DerivedArtifact {
    DerivedArtifact {
        content_id: key.content_id,
        source_version: key.source_version,
        pipeline: key.pipeline.clone(),
        vector_digest,
        signature: Some(ArtifactSignature {
            signer: String::from(signer),
            signature: [sig_byte; 32],
        }),
    }
}

proptest! {
    #[test]
    fn new_clamps_zero_budget_and_starts_empty(budget in 0u32..=100u32) {
        let queue = VectorJobQueue::new(budget);
        prop_assert_eq!(queue.max_attempts(), budget.max(1));
        prop_assert!(queue.is_empty());
        prop_assert_eq!(queue.job_count(), 0);
        prop_assert_eq!(queue.vector_count(), 0);
        prop_assert!(queue.queued_jobs().is_empty());
        prop_assert!(queue.claimed_jobs().is_empty());
        prop_assert!(queue.dead_lettered().is_empty());
    }

    #[test]
    fn enqueue_coalesces_duplicates_and_rejects_key_conflicts(
        content_a in arb_id(),
        content_b in arb_id(),
        ver_a in 0u64..1_000u64,
        ver_b in 0u64..1_000u64,
        pipe_a in arb_pipeline(),
        pipe_b in arb_pipeline(),
        idem_a in arb_id(),
        idem_b in arb_id(),
    ) {
        let mut queue = VectorJobQueue::new(3);
        let first = queue.enqueue(content_a, ver_a, pipe_a.clone(), idem_a);
        let Ok(EnqueueOutcome::Queued(key_a)) = first else {
            prop_assert!(false, "initial enqueue must return Queued");
            return Ok(());
        };
        prop_assert_eq!(queue.job_count(), 1);
        prop_assert!(!queue.is_empty());

        // Same key + same idempotency key -> Duplicate.
        let dup_same = queue.enqueue(content_a, ver_a, pipe_a.clone(), idem_a);
        prop_assert_eq!(dup_same, Ok(EnqueueOutcome::Duplicate(key_a.clone())));
        prop_assert_eq!(queue.job_count(), 1);

        // Same key + different idempotency key -> Duplicate.
        if idem_b != idem_a {
            let dup_other = queue.enqueue(content_a, ver_a, pipe_a.clone(), idem_b);
            prop_assert_eq!(dup_other, Ok(EnqueueOutcome::Duplicate(key_a.clone())));
            prop_assert_eq!(queue.job_count(), 1);
        }

        // Different job key + already-bound idempotency key -> IdempotencyKeyConflict.
        let key_b = JobKey {
            content_id: content_b,
            source_version: ver_b,
            pipeline: pipe_b.clone(),
        };
        if key_b != key_a {
            let conflict = queue.enqueue(content_b, ver_b, pipe_b, idem_a);
            prop_assert_eq!(conflict, Err(VectorJobError::IdempotencyKeyConflict(idem_a)));
            prop_assert_eq!(queue.job_count(), 1);
        }
    }

    #[test]
    fn attempt_budget_retries_then_dead_letters_with_phase_conservation(
        content_id in arb_id(),
        source_version in 0u64..10_000u64,
        pipeline in arb_pipeline(),
        idem_key in arb_id(),
        max_attempts in 1u32..=6u32,
    ) {
        let mut queue = VectorJobQueue::new(max_attempts);
        let Ok(EnqueueOutcome::Queued(key)) =
            queue.enqueue(content_id, source_version, pipeline, idem_key)
        else {
            prop_assert!(false, "initial enqueue must succeed");
            return Ok(());
        };

        for attempt in 1..=max_attempts {
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Queued));
            prop_assert!(queue.claim(&key).is_ok());
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            prop_assert_eq!(queue.remaining_attempts(&key), Some(max_attempts - attempt));
            prop_assert_eq!(queue.claimed_jobs(), vec![&key]);

            // Double claim must fail with WrongPhase(Claimed).
            prop_assert_eq!(
                queue.claim(&key),
                Err(VectorJobError::WrongPhase {
                    key: key.clone(),
                    phase: JobPhase::Claimed,
                })
            );

            let phase_after_fail = queue.fail(&key);
            if attempt < max_attempts {
                prop_assert_eq!(phase_after_fail, Ok(JobPhase::Queued));
                prop_assert_eq!(queue.queued_jobs(), vec![&key]);
                prop_assert!(queue.dead_lettered().is_empty());
            } else {
                prop_assert_eq!(phase_after_fail, Ok(JobPhase::DeadLettered));
                prop_assert_eq!(queue.dead_lettered(), vec![&key]);
                prop_assert!(queue.queued_jobs().is_empty());
            }

            let total_phases = queue.count_in_phase(JobPhase::Queued)
                + queue.count_in_phase(JobPhase::Claimed)
                + queue.count_in_phase(JobPhase::Indexed)
                + queue.count_in_phase(JobPhase::DeadLettered);
            prop_assert_eq!(total_phases, queue.job_count());
        }

        // Terminal DeadLettered job rejects further claim and fail.
        prop_assert_eq!(
            queue.claim(&key),
            Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase: JobPhase::DeadLettered,
            })
        );
        prop_assert_eq!(
            queue.fail(&key),
            Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase: JobPhase::DeadLettered,
            })
        );
    }

    #[test]
    fn lineage_and_signature_gates_reject_before_indexing_and_preserve_claim(
        content_id in arb_id(),
        source_version in 0u64..10_000u64,
        pipeline in arb_pipeline(),
        idem_key in arb_id(),
        vector_digest in arb_id(),
        good_sig in 1u8..=254u8,
    ) {
        let verifier = FixedVerifier {
            expected_signer: String::from("embed-svc"),
            expected_sig_byte: good_sig,
        };
        let mut queue = VectorJobQueue::new(2);
        let Ok(EnqueueOutcome::Queued(key)) =
            queue.enqueue(content_id, source_version, pipeline.clone(), idem_key)
        else {
            prop_assert!(false, "initial enqueue must succeed");
            return Ok(());
        };
        prop_assert!(queue.claim(&key).is_ok());

        // Wrong source_version -> LineageMismatch.
        let mut wrong_ver = make_signed_artifact(&key, vector_digest, "embed-svc", good_sig);
        wrong_ver.source_version = source_version.wrapping_add(1);
        prop_assert_eq!(
            queue.complete(&key, &wrong_ver, &verifier),
            Err(VectorJobError::LineageMismatch { key: key.clone() })
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // Unsigned artifact -> UnsignedArtifact.
        let mut unsigned = make_signed_artifact(&key, vector_digest, "embed-svc", good_sig);
        unsigned.signature = None;
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &verifier),
            Err(VectorJobError::UnsignedArtifact)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);

        // Invalid signature -> InvalidSignature.
        let bad_sig = make_signed_artifact(&key, vector_digest, "embed-svc", good_sig.wrapping_add(1));
        prop_assert_eq!(
            queue.complete(&key, &bad_sig, &verifier),
            Err(VectorJobError::InvalidSignature)
        );
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert!(!queue.has_vector(&content_id, &pipeline));

        // Valid signed artifact completes the still-claimed job.
        let valid = make_signed_artifact(&key, vector_digest, "embed-svc", good_sig);
        let completed = queue.complete(&key, &valid, &verifier);
        prop_assert!(completed.as_ref().is_ok_and(IndexOutcome::is_indexed));
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Indexed));
        prop_assert_eq!(queue.vector_count(), 1);
        prop_assert!(queue.has_vector(&content_id, &pipeline));
    }

    #[test]
    fn differing_pipeline_identities_stay_in_separate_spaces(
        content_id in arb_id(),
        source_version in 0u64..10_000u64,
        pipe_a in arb_pipeline(),
        bump_field in 0u8..4u8,
        digest_a in arb_id(),
        digest_b in arb_id(),
    ) {
        let mut pipe_b = pipe_a.clone();
        match bump_field {
            0 => pipe_b.provider.push_str("-v2"),
            1 => pipe_b.model.push_str("-v2"),
            2 => pipe_b.model_revision.push_str("-v2"),
            _ => pipe_b.preprocess_revision.push_str("-v2"),
        }
        prop_assert_ne!(&pipe_a, &pipe_b);

        let verifier = FixedVerifier {
            expected_signer: String::from("svc"),
            expected_sig_byte: 7,
        };
        let mut queue = VectorJobQueue::new(2);
        let idem_a: IdempotencyKey = [1u8; 32];
        let idem_b: IdempotencyKey = [2u8; 32];

        let Ok(EnqueueOutcome::Queued(key_a)) =
            queue.enqueue(content_id, source_version, pipe_a.clone(), idem_a)
        else {
            prop_assert!(false, "enqueue A must succeed");
            return Ok(());
        };
        let Ok(EnqueueOutcome::Queued(key_b)) =
            queue.enqueue(content_id, source_version, pipe_b.clone(), idem_b)
        else {
            prop_assert!(false, "enqueue B must succeed");
            return Ok(());
        };

        prop_assert!(queue.claim(&key_a).is_ok());
        prop_assert!(queue.claim(&key_b).is_ok());
        let art_a = make_signed_artifact(&key_a, digest_a, "svc", 7);
        let art_b = make_signed_artifact(&key_b, digest_b, "svc", 7);
        prop_assert!(queue.complete(&key_a, &art_a, &verifier).is_ok());
        prop_assert!(queue.complete(&key_b, &art_b, &verifier).is_ok());

        prop_assert_eq!(queue.vector_count(), 2);
        let records = queue.vectors_for(&content_id);
        prop_assert_eq!(records.len(), 2);
        prop_assert!(records[0].pipeline < records[1].pipeline);
        prop_assert_eq!(queue.vector(&content_id, &pipe_a).map(|r| r.vector_digest), Some(digest_a));
        prop_assert_eq!(queue.vector(&content_id, &pipe_b).map(|r| r.vector_digest), Some(digest_b));
    }

    #[test]
    fn newer_source_version_replaces_vector_and_repeat_complete_is_idempotent(
        content_id in arb_id(),
        v1 in 0u64..10_000u64,
        delta in 1u64..1_000u64,
        pipeline in arb_pipeline(),
        digest_1 in arb_id(),
        digest_2 in arb_id(),
    ) {
        let v2 = v1.saturating_add(delta);
        let verifier = FixedVerifier {
            expected_signer: String::from("svc"),
            expected_sig_byte: 9,
        };
        let mut queue = VectorJobQueue::new(2);

        let Ok(EnqueueOutcome::Queued(key1)) =
            queue.enqueue(content_id, v1, pipeline.clone(), [10u8; 32])
        else {
            prop_assert!(false, "enqueue v1 must succeed");
            return Ok(());
        };
        prop_assert!(queue.claim(&key1).is_ok());
        let art1 = make_signed_artifact(&key1, digest_1, "svc", 9);
        let out1 = queue.complete(&key1, &art1, &verifier);
        prop_assert!(out1.as_ref().is_ok_and(IndexOutcome::is_indexed));

        // Repeat completion of already-indexed job returns AlreadyIndexed.
        let repeat = queue.complete(&key1, &art1, &verifier);
        prop_assert!(repeat.as_ref().is_ok_and(IndexOutcome::is_already_indexed));
        prop_assert_eq!(queue.vector_count(), 1);

        // Newer source version for same pipeline replaces the single record.
        let Ok(EnqueueOutcome::Queued(key2)) =
            queue.enqueue(content_id, v2, pipeline.clone(), [11u8; 32])
        else {
            prop_assert!(false, "enqueue v2 must succeed");
            return Ok(());
        };
        prop_assert!(queue.claim(&key2).is_ok());
        let art2 = make_signed_artifact(&key2, digest_2, "svc", 9);
        let out2 = queue.complete(&key2, &art2, &verifier);
        prop_assert!(out2.as_ref().is_ok_and(IndexOutcome::is_indexed));
        prop_assert_eq!(queue.vector_count(), 1);

        let stored = queue.vector(&content_id, &pipeline);
        prop_assert_eq!(stored.map(|r| r.source_version), Some(v2));
        prop_assert_eq!(stored.map(|r| r.vector_digest), Some(digest_2));
    }
}

#[test]
fn phase_metadata_and_error_display_are_non_empty() {
    for phase in [
        JobPhase::Queued,
        JobPhase::Claimed,
        JobPhase::Indexed,
        JobPhase::DeadLettered,
    ] {
        assert!(!phase.as_str().is_empty());
        assert_eq!(
            phase.is_terminal(),
            matches!(phase, JobPhase::Indexed | JobPhase::DeadLettered)
        );
        assert_eq!(phase.is_in_flight(), matches!(phase, JobPhase::Claimed));
    }
    let dummy_key = JobKey {
        content_id: [0u8; 32],
        source_version: 0,
        pipeline: PipelineIdentity {
            provider: String::from("p"),
            model: String::from("m"),
            model_revision: String::from("r"),
            preprocess_revision: String::from("pre"),
        },
    };
    for err in [
        VectorJobError::UnknownJob(dummy_key.clone()),
        VectorJobError::WrongPhase {
            key: dummy_key.clone(),
            phase: JobPhase::Queued,
        },
        VectorJobError::IdempotencyKeyConflict([0u8; 32]),
        VectorJobError::LineageMismatch { key: dummy_key },
        VectorJobError::UnsignedArtifact,
        VectorJobError::InvalidSignature,
    ] {
        assert!(!format!("{err}").is_empty());
    }
}
