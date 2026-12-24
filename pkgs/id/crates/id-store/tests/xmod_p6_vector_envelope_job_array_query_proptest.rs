//! Cross-module Phase 6 property-based tests spanning `vector_envelope`,
//! `vector_job`, and `array_query` (#4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use proptest::prelude::*;

use id_core::array_address::ArrayAddress;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, CursorPager, MAX_CURSOR_LEN, QueryRow, QueryScope,
    SORT_PROFILE, TerminalReason,
};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, pipeline_context,
};
use id_store::vector_job::{
    EnqueueOutcome, JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};

fn clean_field() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._\\-]{1,20}"
}

fn addr(parts: &[&[u8]]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.to_vec())).collect())
}

proptest! {
    #[test]
    fn pipeline_context_rejects_pipes_and_empty_fields(
        provider in clean_field(),
        model in clean_field(),
        model_rev in clean_field(),
        pre_rev in clean_field(),
        source_version in any::<u64>(),
    ) {
        prop_assert_eq!(VECTOR_ARTIFACT_DOMAIN, "id/vector-artifact/v1");
        let verifier = EnvelopeArtifactVerifier::new();
        prop_assert_eq!(verifier.registered_len(), 0);

        let valid = PipelineIdentity {
            provider: provider.clone(),
            model: model.clone(),
            model_revision: model_rev.clone(),
            preprocess_revision: pre_rev.clone(),
        };
        let ctx = pipeline_context(&valid, source_version).unwrap();
        prop_assert_eq!(
            ctx,
            format!("v1|{provider}|{model}|{model_rev}|{pre_rev}|{source_version}")
        );

        let mut with_pipe = valid.clone();
        with_pipe.model = format!("{model}|bad");
        prop_assert!(pipeline_context(&with_pipe, source_version).is_none());

        let mut with_empty = valid;
        with_empty.provider.clear();
        prop_assert!(pipeline_context(&with_empty, source_version).is_none());
    }

    #[test]
    fn vector_job_queue_idempotency_conflict_and_dead_letter_budget(
        content_a in any::<[u8; 32]>(),
        content_b in any::<[u8; 32]>(),
        idem_key in any::<[u8; 32]>(),
        source_version in any::<u64>(),
        max_attempts in 1u32..=5u32,
        provider in clean_field(),
    ) {
        prop_assume!(content_a != content_b);
        let pipeline = PipelineIdentity {
            provider,
            model: "embed-v1".to_owned(),
            model_revision: "r1".to_owned(),
            preprocess_revision: "p1".to_owned(),
        };

        let mut queue = VectorJobQueue::new(max_attempts);
        let first = queue
            .enqueue(content_a, source_version, pipeline.clone(), idem_key)
            .unwrap();
        let EnqueueOutcome::Queued(job_key) = first else {
            panic!("first enqueue must return Queued");
        };
        prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::Queued));
        prop_assert_eq!(queue.attempts(&job_key), Some(0));

        // Re-enqueuing the same job coalesces to Duplicate.
        let dup = queue
            .enqueue(content_a, source_version, pipeline.clone(), idem_key)
            .unwrap();
        prop_assert_eq!(dup, EnqueueOutcome::Duplicate(job_key.clone()));

        // Reusing the same idempotency key for a different content ID conflicts.
        let conflict = queue.enqueue(content_b, source_version, pipeline, idem_key);
        prop_assert_eq!(conflict, Err(VectorJobError::IdempotencyKeyConflict(idem_key)));

        // Exhaust attempts to reach DeadLettered.
        for attempt in 1..=max_attempts {
            queue.claim(&job_key).unwrap();
            prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&job_key), Some(attempt));
            let next_phase = queue.fail(&job_key).unwrap();
            if attempt < max_attempts {
                prop_assert_eq!(next_phase, JobPhase::Queued);
            } else {
                prop_assert_eq!(next_phase, JobPhase::DeadLettered);
            }
        }
        prop_assert_eq!(queue.dead_lettered(), vec![&job_key]);
    }

    #[test]
    fn array_query_pager_exhausts_matching_prefix_in_sorted_order(
        pager_key in any::<[u8; 32]>(),
        raw_suffixes in proptest::collection::vec("[a-z0-9]{1,8}", 1..=16),
        page_size in 1usize..=5usize,
    ) {
        prop_assert_eq!(SORT_PROFILE, "address-asc/v1");
        prop_assert_eq!(MAX_CURSOR_LEN, 32_768);

        let unique: BTreeSet<String> = raw_suffixes.into_iter().collect();
        let mut rows: Vec<QueryRow> = unique
            .iter()
            .map(|s| QueryRow::new(addr(&[b"match", s.as_bytes()]), s.as_bytes().to_vec()))
            .collect();
        rows.push(QueryRow::new(addr(&[b"other", b"skip"]), b"ignored".to_vec()));

        let snap = ArraySnapshot::new(rows).unwrap();
        let pager = CursorPager::new(pager_key);
        let scope = QueryScope::new("tenant-p6", "ns-p6");
        let other_scope = QueryScope::new("tenant-other", "ns-p6");
        let query = ArrayQuery::new(addr(&[b"match"]));

        let mut collected = Vec::new();
        let mut page = pager
            .first_page(&scope, &query, &snap, page_size, None)
            .unwrap();
        loop {
            prop_assert_eq!(page.snapshot(), snap.token());
            for row in page.rows() {
                collected.push(String::from_utf8(row.payload().to_vec()).unwrap());
            }
            match page.next_cursor() {
                Some(cursor) => {
                    // Cursor must not replay under a different scope.
                    prop_assert!(
                        pager
                            .next_page(&other_scope, &query, &snap, cursor, page_size, None)
                            .is_err()
                    );
                    page = pager
                        .next_page(&scope, &query, &snap, cursor, page_size, None)
                        .unwrap();
                }
                None => {
                    prop_assert_eq!(page.terminal(), Some(TerminalReason::Completed));
                    break;
                }
            }
        }

        let expected: Vec<String> = unique.into_iter().collect();
        prop_assert_eq!(collected, expected);

        // Pre-cancelled flag terminates without rows.
        let cancel = CancelFlag::new();
        cancel.cancel();
        prop_assert!(cancel.is_cancelled());
        let cancelled = pager
            .first_page(&scope, &query, &snap, page_size, Some(&cancel))
            .unwrap();
        prop_assert_eq!(cancelled.terminal(), Some(TerminalReason::Cancelled));
    }
}
