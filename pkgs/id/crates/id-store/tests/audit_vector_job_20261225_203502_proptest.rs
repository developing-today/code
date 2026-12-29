#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Property-based audit tests for `id_store::vector_job`.
//!
//! Producer batch: `id-store-audit-vector-job-20261225-203502-v1` (Refs #4405).

use std::collections::BTreeSet;

use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, ContentId, DerivedArtifact, EnqueueOutcome,
    IdempotencyKey, IndexOutcome, JobKey, JobPhase, PipelineIdentity, SourceVersion,
    VectorJobError, VectorJobQueue, VectorRecord,
};
use proptest::prelude::*;

struct ExpectedSigVerifier {
    expected_signer: String,
    expected_sig: [u8; 32],
}

impl ArtifactVerifier for ExpectedSigVerifier {
    fn verify(&self, artifact: &DerivedArtifact) -> bool {
        matches!(
            &artifact.signature,
            Some(sig) if sig.signer == self.expected_signer && sig.signature == self.expected_sig
        )
    }
}

fn arb_tok() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,12}"
}

fn arb_pipeline() -> impl Strategy<Value = PipelineIdentity> {
    (arb_tok(), arb_tok(), arb_tok(), arb_tok()).prop_map(
        |(provider, model, model_revision, preprocess_revision)| PipelineIdentity {
            provider,
            model,
            model_revision,
            preprocess_revision,
        },
    )
}

fn signed_artifact(
    key: &JobKey,
    vector_digest: [u8; 32],
    signer: &str,
    signature: [u8; 32],
) -> DerivedArtifact {
    DerivedArtifact {
        content_id: key.content_id,
        source_version: key.source_version,
        pipeline: key.pipeline.clone(),
        vector_digest,
        signature: Some(ArtifactSignature {
            signer: signer.to_owned(),
            signature,
        }),
    }
}

proptest! {
    #[test]
    fn prop_enqueue_idempotency_and_key_conflict_isolation(
        content_a in any::<ContentId>(),
        content_b in any::<ContentId>(),
        version in any::<SourceVersion>(),
        pipeline in arb_pipeline(),
        idem_a in any::<IdempotencyKey>(),
        idem_b in any::<IdempotencyKey>(),
    ) {
        prop_assume!(content_a != content_b);
        prop_assume!(idem_a != idem_b);

        let mut queue = VectorJobQueue::new(3);
        let first = queue
            .enqueue(content_a, version, pipeline.clone(), idem_a)
            .expect("first enqueue succeeds");
        prop_assert!(first.is_queued());
        let key_a = first.key().clone();
        prop_assert_eq!(queue.phase(&key_a), Some(JobPhase::Queued));
        prop_assert_eq!(queue.attempts(&key_a), Some(0));

        // Redelivering same job with same idempotency key coalesces.
        let dup_same = queue
            .enqueue(content_a, version, pipeline.clone(), idem_a)
            .expect("same key duplicate coalesces");
        prop_assert_eq!(dup_same, EnqueueOutcome::Duplicate(key_a.clone()));

        // Redelivering same job with a new idempotency key also coalesces.
        let dup_fresh = queue
            .enqueue(content_a, version, pipeline.clone(), idem_b)
            .expect("fresh key duplicate coalesces");
        prop_assert_eq!(dup_fresh, EnqueueOutcome::Duplicate(key_a.clone()));
        prop_assert_eq!(queue.job_count(), 1);

        // Reusing idem_a for a different job is rejected with IdempotencyKeyConflict.
        let conflict = queue.enqueue(content_b, version, pipeline, idem_a);
        prop_assert_eq!(conflict, Err(VectorJobError::IdempotencyKeyConflict(idem_a)));
        prop_assert_eq!(queue.job_count(), 1);
    }

    #[test]
    fn prop_attempt_budget_retry_and_dead_letter_terminal_state(
        max_attempts in 0u32..=6,
        content_id in any::<ContentId>(),
        version in any::<SourceVersion>(),
        pipeline in arb_pipeline(),
        idem in any::<IdempotencyKey>(),
        digest in any::<[u8; 32]>(),
    ) {
        let mut queue = VectorJobQueue::new(max_attempts);
        let effective = max_attempts.max(1);
        prop_assert_eq!(queue.max_attempts(), effective);

        let key = queue
            .enqueue(content_id, version, pipeline, idem)
            .expect("enqueue")
            .key()
            .clone();

        for attempt in 1..=effective {
            queue.claim(&key).expect("claim succeeds");
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            prop_assert_eq!(queue.remaining_attempts(&key), Some(effective - attempt));

            // Double-claim while Claimed fails with WrongPhase.
            prop_assert_eq!(
                queue.claim(&key),
                Err(VectorJobError::WrongPhase {
                    key: key.clone(),
                    phase: JobPhase::Claimed,
                })
            );

            let next_phase = queue.fail(&key).expect("fail succeeds");
            if attempt < effective {
                prop_assert_eq!(next_phase, JobPhase::Queued);
                prop_assert!(queue.dead_lettered().is_empty());
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
                prop_assert_eq!(queue.dead_lettered(), vec![&key]);
            }
        }

        // Terminal DeadLettered job rejects claim, fail, and complete.
        let verifier = ExpectedSigVerifier {
            expected_signer: "svc".to_owned(),
            expected_sig: [0x77; 32],
        };
        let art = signed_artifact(&key, digest, "svc", [0x77; 32]);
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
        prop_assert_eq!(
            queue.complete(&key, &art, &verifier),
            Err(VectorJobError::WrongPhase {
                key: key.clone(),
                phase: JobPhase::DeadLettered,
            })
        );
        prop_assert_eq!(queue.vector_count(), 0);
    }

    #[test]
    fn prop_signature_and_lineage_gates_reject_before_indexing_and_keep_claimed(
        content_id in any::<ContentId>(),
        version in any::<SourceVersion>(),
        pipeline in arb_pipeline(),
        idem in any::<IdempotencyKey>(),
        digest in any::<[u8; 32]>(),
        sig_bytes in any::<[u8; 32]>(),
    ) {
        let mut queue = VectorJobQueue::new(2);
        let key = queue
            .enqueue(content_id, version, pipeline.clone(), idem)
            .expect("enqueue")
            .key()
            .clone();
        queue.claim(&key).expect("claim");

        let verifier = ExpectedSigVerifier {
            expected_signer: "embed-svc".to_owned(),
            expected_sig: sig_bytes,
        };

        // 1. Mismatched content_id.
        let mut bad_content = signed_artifact(&key, digest, "embed-svc", sig_bytes);
        bad_content.content_id[0] ^= 0xff;
        prop_assert_eq!(
            queue.complete(&key, &bad_content, &verifier),
            Err(VectorJobError::LineageMismatch { key: key.clone() })
        );

        // 2. Mismatched source_version.
        let mut bad_ver = signed_artifact(&key, digest, "embed-svc", sig_bytes);
        bad_ver.source_version = bad_ver.source_version.wrapping_add(1);
        prop_assert_eq!(
            queue.complete(&key, &bad_ver, &verifier),
            Err(VectorJobError::LineageMismatch { key: key.clone() })
        );

        // 3. Mismatched pipeline model_revision.
        let mut bad_pipe = signed_artifact(&key, digest, "embed-svc", sig_bytes);
        bad_pipe.pipeline.model_revision.push_str("-other");
        prop_assert_eq!(
            queue.complete(&key, &bad_pipe, &verifier),
            Err(VectorJobError::LineageMismatch { key: key.clone() })
        );

        // 4. Unsigned artifact.
        let mut unsigned = signed_artifact(&key, digest, "embed-svc", sig_bytes);
        unsigned.signature = None;
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &verifier),
            Err(VectorJobError::UnsignedArtifact)
        );

        // 5. Invalid signature bytes.
        let mut wrong_sig = sig_bytes;
        wrong_sig[0] ^= 0x01;
        let bad_sig_art = signed_artifact(&key, digest, "embed-svc", wrong_sig);
        prop_assert_eq!(
            queue.complete(&key, &bad_sig_art, &verifier),
            Err(VectorJobError::InvalidSignature)
        );

        // None of the rejected completions indexed anything; job remains Claimed.
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
        prop_assert_eq!(queue.vector_count(), 0);
        prop_assert!(!queue.has_vector(&content_id, &pipeline));

        // Valid signed artifact now succeeds and stores the exact VectorRecord.
        let valid_art = signed_artifact(&key, digest, "embed-svc", sig_bytes);
        let expected_record = VectorRecord {
            content_id,
            pipeline: pipeline.clone(),
            source_version: version,
            vector_digest: digest,
        };
        let indexed = queue
            .complete(&key, &valid_art, &verifier)
            .expect("valid complete succeeds");
        prop_assert_eq!(indexed, IndexOutcome::Indexed(expected_record.clone()));
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Indexed));
        prop_assert_eq!(queue.vector_count(), 1);
        prop_assert_eq!(queue.vector(&content_id, &pipeline), Some(&expected_record));

        // Replay returns AlreadyIndexed without adding a second vector.
        let replay = queue
            .complete(&key, &valid_art, &verifier)
            .expect("replay returns AlreadyIndexed");
        prop_assert_eq!(replay, IndexOutcome::AlreadyIndexed(expected_record));
        prop_assert_eq!(queue.vector_count(), 1);
    }

    #[test]
    fn prop_distinct_pipeline_identities_stay_separate_spaces(
        content_id in any::<ContentId>(),
        version in any::<SourceVersion>(),
        base in arb_pipeline(),
        digests in proptest::collection::vec(any::<[u8; 32]>(), 5..=5),
    ) {
        let mut p_provider = base.clone();
        p_provider.provider.push_str("-alt");
        let mut p_model = base.clone();
        p_model.model.push_str("-alt");
        let mut p_rev = base.clone();
        p_rev.model_revision.push_str("-alt");
        let mut p_prep = base.clone();
        p_prep.preprocess_revision.push_str("-alt");

        let pipelines = [base, p_provider, p_model, p_rev, p_prep];
        let verifier = ExpectedSigVerifier {
            expected_signer: "svc".to_owned(),
            expected_sig: [0x55; 32],
        };
        let mut queue = VectorJobQueue::new(1);

        for (idx, (pipe, digest)) in pipelines.iter().zip(digests.iter()).enumerate() {
            let mut idem = [0u8; 32];
            idem[0] = u8::try_from(idx).expect("idx fits u8");
            let key = queue
                .enqueue(content_id, version, pipe.clone(), idem)
                .expect("enqueue")
                .key()
                .clone();
            queue.claim(&key).expect("claim");
            let art = signed_artifact(&key, *digest, "svc", [0x55; 32]);
            let res = queue.complete(&key, &art, &verifier).expect("complete");
            prop_assert!(res.is_indexed());
        }

        prop_assert_eq!(queue.vector_count(), 5);
        let listed = queue.vectors_for(&content_id);
        prop_assert_eq!(listed.len(), 5);
        for pair in listed.windows(2) {
            prop_assert!(pair[0].pipeline < pair[1].pipeline);
        }
        for (pipe, digest) in pipelines.iter().zip(digests.iter()) {
            let rec = queue.vector(&content_id, pipe).expect("vector exists");
            prop_assert_eq!(rec.vector_digest, *digest);
        }
    }

    #[test]
    fn prop_newer_source_version_replaces_vector_in_same_pipeline_space(
        content_id in any::<ContentId>(),
        v1 in 0u64..1000,
        delta in 1u64..1000,
        pipeline in arb_pipeline(),
        digest_1 in any::<[u8; 32]>(),
        digest_2 in any::<[u8; 32]>(),
    ) {
        let v2 = v1 + delta;
        let verifier = ExpectedSigVerifier {
            expected_signer: "svc".to_owned(),
            expected_sig: [0x99; 32],
        };
        let mut queue = VectorJobQueue::new(2);

        let k1 = queue
            .enqueue(content_id, v1, pipeline.clone(), [0x01; 32])
            .expect("enqueue v1")
            .key()
            .clone();
        queue.claim(&k1).expect("claim v1");
        queue
            .complete(&k1, &signed_artifact(&k1, digest_1, "svc", [0x99; 32]), &verifier)
            .expect("complete v1");

        let k2 = queue
            .enqueue(content_id, v2, pipeline.clone(), [0x02; 32])
            .expect("enqueue v2")
            .key()
            .clone();
        queue.claim(&k2).expect("claim v2");
        queue
            .complete(&k2, &signed_artifact(&k2, digest_2, "svc", [0x99; 32]), &verifier)
            .expect("complete v2");

        prop_assert_eq!(queue.job_count(), 2);
        prop_assert_eq!(queue.count_in_phase(JobPhase::Indexed), 2);
        prop_assert_eq!(queue.vector_count(), 1);
        let stored = queue.vector(&content_id, &pipeline).expect("stored vector");
        prop_assert_eq!(stored.source_version, v2);
        prop_assert_eq!(stored.vector_digest, digest_2);
    }

    #[test]
    fn prop_phase_counts_and_observability_invariants_across_mixed_queue(
        targets in proptest::collection::vec(0u8..4, 1..=10),
        pipeline in arb_pipeline(),
    ) {
        let verifier = ExpectedSigVerifier {
            expected_signer: "svc".to_owned(),
            expected_sig: [0x12; 32],
        };
        let mut queue = VectorJobQueue::new(1);
        let mut seen_keys = BTreeSet::new();

        for (i, target_state) in targets.iter().enumerate() {
            let mut cid = [0u8; 32];
            cid[0] = u8::try_from(i).expect("i fits u8");
            let mut idem = [0u8; 32];
            idem[0] = u8::try_from(i).expect("i fits u8");
            idem[1] = 0xEE;
            let key = queue
                .enqueue(cid, 1, pipeline.clone(), idem)
                .expect("enqueue")
                .key()
                .clone();
            seen_keys.insert(key.clone());

            match target_state {
                0 => {} // Queued
                1 => {
                    queue.claim(&key).expect("claim");
                }
                2 => {
                    queue.claim(&key).expect("claim");
                    let art = signed_artifact(&key, [0xAB; 32], "svc", [0x12; 32]);
                    queue.complete(&key, &art, &verifier).expect("complete");
                }
                _ => {
                    queue.claim(&key).expect("claim");
                    let ph = queue.fail(&key).expect("fail to dlq");
                    prop_assert_eq!(ph, JobPhase::DeadLettered);
                }
            }
        }

        let q = queue.count_in_phase(JobPhase::Queued);
        let c = queue.count_in_phase(JobPhase::Claimed);
        let ix = queue.count_in_phase(JobPhase::Indexed);
        let dlq = queue.count_in_phase(JobPhase::DeadLettered);

        prop_assert_eq!(q + c + ix + dlq, queue.job_count());
        prop_assert_eq!(queue.job_count(), seen_keys.len());
        prop_assert_eq!(queue.queued_jobs().len(), q);
        prop_assert_eq!(queue.claimed_jobs().len(), c);
        prop_assert_eq!(queue.dead_lettered().len(), dlq);
        prop_assert_eq!(queue.vector_count(), ix);

        // Unknown job key fails cleanly across claim/fail/complete.
        let unknown = JobKey {
            content_id: [0xFF; 32],
            source_version: 999,
            pipeline,
        };
        prop_assert_eq!(queue.claim(&unknown), Err(VectorJobError::UnknownJob(unknown.clone())));
        prop_assert_eq!(queue.fail(&unknown), Err(VectorJobError::UnknownJob(unknown.clone())));
        let dummy_art = signed_artifact(&unknown, [0x00; 32], "svc", [0x12; 32]);
        prop_assert_eq!(
            queue.complete(&unknown, &dummy_art, &verifier),
            Err(VectorJobError::UnknownJob(unknown))
        );
    }
}
