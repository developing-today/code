//! Phase 15 cross-module property-based tests for `vector_envelope`, `vector_job`,
//! `array_query`, `reference_generation`, and `use_count_bounds` (`Refs #4405`).
//!
//! Validates:
//! - [`pipeline_context`] delimiter/empty-field rejection and [`VectorJobQueue`] idempotency,
//!   conflict detection, and dead-letter attempt exhaustion.
//! - [`CursorPager`] sorted prefix exhaustion, cross-scope cursor rejection, and pre-cancellation.
//! - [`GenerationAuthority`] monotonic non-reuse across tombstone/resurrection cycles paired with
//!   [`HostUseEnforcer`] finite limit enforcement and JSON round-trip fidelity.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, CursorPager, MAX_CURSOR_LEN, QueryRow, QueryScope,
    SORT_PROFILE, TerminalReason,
};
use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase,
};
use id_store::use_count_bounds::{CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision};
use id_store::vector_envelope::{
    EnvelopeArtifactVerifier, VECTOR_ARTIFACT_DOMAIN, pipeline_context,
};
use id_store::vector_job::{
    EnqueueOutcome, JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

fn clean_field() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._\\-]{1,20}"
}

fn addr(parts: &[&[u8]]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.to_vec())).collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `pipeline_context` must reject pipe delimiters and empty fields, and
    /// `VectorJobQueue` must coalesce duplicates, reject conflicting idempotency
    /// keys, and dead-letter after `max_attempts` failures.
    #[test]
    fn vector_envelope_pipeline_context_and_job_queue_lifecycle(
        provider in clean_field(),
        model in clean_field(),
        model_rev in clean_field(),
        pre_rev in clean_field(),
        content_a in any::<[u8; 32]>(),
        content_b in any::<[u8; 32]>(),
        idem_key in any::<[u8; 32]>(),
        source_version in any::<u64>(),
        max_attempts in 1u32..=4u32,
    ) {
        prop_assume!(content_a != content_b);
        prop_assert_eq!(VECTOR_ARTIFACT_DOMAIN, "id/vector-artifact/v1");
        let verifier = EnvelopeArtifactVerifier::new();
        prop_assert_eq!(verifier.registered_len(), 0);

        let identity = PipelineIdentity {
            provider: provider.clone(),
            model: model.clone(),
            model_revision: model_rev.clone(),
            preprocess_revision: pre_rev.clone(),
        };
        let ctx = pipeline_context(&identity, source_version).unwrap();
        prop_assert_eq!(
            ctx,
            format!("v1|{provider}|{model}|{model_rev}|{pre_rev}|{source_version}")
        );

        let mut with_pipe = identity.clone();
        with_pipe.provider = format!("{provider}|bad");
        prop_assert!(pipeline_context(&with_pipe, source_version).is_none());

        let mut with_empty = identity.clone();
        with_empty.model.clear();
        prop_assert!(pipeline_context(&with_empty, source_version).is_none());

        let mut queue = VectorJobQueue::new(max_attempts);
        let first = queue
            .enqueue(content_a, source_version, identity.clone(), idem_key)
            .unwrap();
        let EnqueueOutcome::Queued(job_key) = first else {
            panic!("expected Queued on first enqueue");
        };
        prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::Queued));

        let dup = queue
            .enqueue(content_a, source_version, identity.clone(), idem_key)
            .unwrap();
        prop_assert_eq!(dup, EnqueueOutcome::Duplicate(job_key.clone()));

        let conflict = queue.enqueue(content_b, source_version, identity, idem_key);
        prop_assert_eq!(conflict, Err(VectorJobError::IdempotencyKeyConflict(idem_key)));

        for attempt in 1..=max_attempts {
            queue.claim(&job_key).unwrap();
            prop_assert_eq!(queue.attempts(&job_key), Some(attempt));
            let next = queue.fail(&job_key).unwrap();
            if attempt < max_attempts {
                prop_assert_eq!(next, JobPhase::Queued);
            } else {
                prop_assert_eq!(next, JobPhase::DeadLettered);
            }
        }
        prop_assert_eq!(queue.dead_lettered(), vec![&job_key]);
    }

    /// `CursorPager` must exhaust matching prefix rows in deterministic ascending
    /// address order, reject cross-scope cursor replay, and honor pre-cancellation.
    #[test]
    fn array_query_cursor_pager_monotonic_exhaustion_and_scope_bounds(
        pager_key in any::<[u8; 32]>(),
        raw_suffixes in prop::collection::vec("[a-z0-9]{1,8}", 1..=16),
        page_size in 1usize..=5usize,
    ) {
        prop_assert_eq!(SORT_PROFILE, "address-asc/v1");
        prop_assert_eq!(MAX_CURSOR_LEN, 32_768);

        let unique: BTreeSet<String> = raw_suffixes.into_iter().collect();
        let mut rows: Vec<QueryRow> = unique
            .iter()
            .map(|s| QueryRow::new(addr(&[b"p15", s.as_bytes()]), s.as_bytes().to_vec()))
            .collect();
        rows.push(QueryRow::new(addr(&[b"other", b"skip"]), b"skip".to_vec()));

        let snap = ArraySnapshot::new(rows).unwrap();
        let pager = CursorPager::new(pager_key);
        let scope = QueryScope::new("tenant-p15", "ns-p15");
        let foreign_scope = QueryScope::new("tenant-foreign", "ns-p15");
        let query = ArrayQuery::new(addr(&[b"p15"]));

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
                    prop_assert!(
                        pager
                            .next_page(&foreign_scope, &query, &snap, cursor, page_size, None)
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

        let cancel = CancelFlag::new();
        cancel.cancel();
        let cancelled = pager
            .first_page(&scope, &query, &snap, page_size, Some(&cancel))
            .unwrap();
        prop_assert_eq!(cancelled.terminal(), Some(TerminalReason::Cancelled));
    }

    /// `GenerationAuthority` must never reuse storage keys across tombstone/resurrection
    /// cycles, and `HostUseEnforcer` must enforce finite limits and round-trip via JSON.
    #[test]
    fn reference_generation_non_reuse_and_host_use_enforcer_bounds(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        fence_tick in 0u64..1_000_000u64,
        grant_id in "[a-z0-9\\-]{1,20}",
        limit in 0u64..=16u64,
    ) {
        let canonical = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();
        prop_assert!(auth.deletion_enabled());

        let g0 = auth.register(canonical).unwrap();
        prop_assert_eq!(g0.generation, 0);
        prop_assert!(auth.is_retrievable(&canonical));

        let fence = auth.fence_tombstone(&canonical, fence_tick).unwrap();
        prop_assert_eq!(fence.key, g0);
        prop_assert_eq!(auth.phase(&canonical, 0), Ok(Some(GenerationPhase::Tombstoned)));
        prop_assert!(!auth.is_retrievable(&canonical));

        let g1 = auth.begin_resurrection(&canonical).unwrap();
        prop_assert_eq!(g1.generation, 1);
        prop_assert_ne!(g1, g0);
        auth.commit_resurrection(&canonical).unwrap();
        prop_assert_eq!(auth.phase(&canonical, 1), Ok(Some(GenerationPhase::Live)));
        prop_assert!(matches!(
            auth.register(canonical),
            Err(GenerationError::AlreadyRegistered(_))
        ));

        let grant = CapabilityGrant::new(grant_id, "cap.vector.read", "actor-p15");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit));
        for step in 1..=limit {
            prop_assert!(enforcer.would_admit());
            prop_assert_eq!(
                enforcer.record_use(),
                UseDecision::Admitted {
                    used: step,
                    remaining: Some(limit - step),
                }
            );
        }
        prop_assert!(!enforcer.would_admit());
        prop_assert_eq!(enforcer.record_use(), UseDecision::DeniedLocalLimit { limit });

        let json = serde_json::to_string(&enforcer).unwrap();
        let decoded: HostUseEnforcer = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, enforcer);
    }
}
