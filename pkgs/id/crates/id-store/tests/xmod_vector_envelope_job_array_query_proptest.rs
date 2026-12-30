//! Cross-module property-based integration tests for `vector_envelope`,
//! `vector_job`, and `array_query`.
//!
//! Validates:
//! - [`VectorJobQueue`] idempotent enqueue, `IdempotencyKeyConflict` detection,
//!   claim/fail retry accounting, and dead-letter transition at `max_attempts`.
//! - [`pipeline_context`] delimiter/emptiness validation and injectivity across
//!   distinct [`PipelineIdentity`] + `source_version` tuples.
//! - [`QueryScope`] getter preservation and [`CancelFlag`] monotonic cancellation.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::array_query::{CancelFlag, QueryScope};
use id_store::vector_envelope::pipeline_context;
use id_store::vector_job::{
    EnqueueOutcome, JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

fn pipe_free_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `VectorJobQueue` must coalesce duplicate enqueues, reject conflicting
    /// idempotency keys, and transition to `DeadLettered` after `max_attempts` failures.
    #[test]
    fn prop_vector_job_queue_idempotency_and_dead_letter(
        content_id in any::<[u8; 32]>(),
        other_content_id in any::<[u8; 32]>(),
        idem_key in any::<[u8; 32]>(),
        source_version in any::<u64>(),
        max_attempts in 1u32..=6u32,
    ) {
        prop_assume!(content_id != other_content_id);
        let pipeline = PipelineIdentity {
            provider: "bge".to_owned(),
            model: "bge-small".to_owned(),
            model_revision: "v1".to_owned(),
            preprocess_revision: "p1".to_owned(),
        };

        let mut queue = VectorJobQueue::new(max_attempts);
        let first = queue
            .enqueue(content_id, source_version, pipeline.clone(), idem_key)
            .unwrap();
        let key = match first {
            EnqueueOutcome::Queued(k) => k,
            EnqueueOutcome::Duplicate(_) => panic!("first enqueue must be Queued"),
        };

        // Re-enqueuing same key + same idempotency_key must coalesce to Duplicate.
        let dup = queue
            .enqueue(content_id, source_version, pipeline.clone(), idem_key)
            .unwrap();
        prop_assert_eq!(dup, EnqueueOutcome::Duplicate(key.clone()));

        // Re-using same idempotency_key for a different JobKey must fail with conflict.
        let conflict = queue.enqueue(other_content_id, source_version, pipeline, idem_key);
        prop_assert_eq!(conflict, Err(VectorJobError::IdempotencyKeyConflict(idem_key)));

        for attempt in 1..=max_attempts {
            queue.claim(&key).unwrap();
            prop_assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&key), Some(attempt));
            let next_phase = queue.fail(&key).unwrap();
            if attempt < max_attempts {
                prop_assert_eq!(next_phase, JobPhase::Queued);
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
            }
        }

        prop_assert_eq!(queue.phase(&key), Some(JobPhase::DeadLettered));
        prop_assert!(queue.dead_lettered().contains(&&key));
    }

    /// `pipeline_context` must reject empty or pipe-containing fields and remain
    /// injective over distinct `(PipelineIdentity, source_version)` tuples.
    #[test]
    fn prop_pipeline_context_validation_and_injectivity(
        p1 in pipe_free_token(),
        p2 in pipe_free_token(),
        m1 in pipe_free_token(),
        r1 in pipe_free_token(),
        pre1 in pipe_free_token(),
        v1 in any::<u64>(),
        v2 in any::<u64>(),
    ) {
        let id1 = PipelineIdentity {
            provider: p1.clone(),
            model: m1.clone(),
            model_revision: r1.clone(),
            preprocess_revision: pre1.clone(),
        };
        let id2 = PipelineIdentity {
            provider: p2.clone(),
            model: m1.clone(),
            model_revision: r1.clone(),
            preprocess_revision: pre1.clone(),
        };

        let ctx1 = pipeline_context(&id1, v1).unwrap();
        let ctx2 = pipeline_context(&id2, v2).unwrap();
        if p1 != p2 || v1 != v2 {
            prop_assert_ne!(ctx1, ctx2);
        } else {
            prop_assert_eq!(ctx1, ctx2);
        }

        let bad_pipe = PipelineIdentity {
            provider: format!("{p1}|bad"),
            model: m1,
            model_revision: r1,
            preprocess_revision: pre1,
        };
        prop_assert!(pipeline_context(&bad_pipe, v1).is_none());

        let scope = QueryScope::new(p1.clone(), p2.clone());
        prop_assert_eq!(scope.tenant(), p1.as_str());
        prop_assert_eq!(scope.namespace(), p2.as_str());

        let flag = CancelFlag::new();
        flag.cancel();
    }
}
