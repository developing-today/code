//! Phase 11 Completion cross-module property-based tests for `array_query`,
//! `numeric_registry`, `vector_envelope`, and `vector_job`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::numeric_value::{
    BigInt, DEFAULT_MAX_MAGNITUDE_BYTES, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue,
};
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, TerminalReason,
};
use id_store::numeric_registry::{
    NumericNamespacePolicy, NumericRegistry, NumericRegistryError,
};
use id_store::vector_envelope::pipeline_context;
use id_store::vector_job::{
    ArtifactSignature, ArtifactVerifier, DerivedArtifact, EnqueueOutcome, IndexOutcome, JobPhase,
    PipelineIdentity, VectorJobError, VectorJobQueue,
};
use proptest::prelude::*;

struct StaticVerifier(bool);

impl ArtifactVerifier for StaticVerifier {
    fn verify(&self, _artifact: &DerivedArtifact) -> bool {
        self.0
    }
}

fn addr(parts: &[&[u8]]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.to_vec())).collect())
}

proptest! {
    #[test]
    fn array_query_paging_reconstructs_rows_and_enforces_cursor_guards(
        key in any::<[u8; 32]>(),
        mut raw_keys in prop::collection::btree_set(1u8..=200, 1..20),
        page_size in 1usize..=6,
    ) {
        let rows: Vec<QueryRow> = raw_keys
            .iter()
            .map(|b| QueryRow::new(addr(&[b"ns", &[*b]]), vec![*b]))
            .collect();
        let snapshot = ArraySnapshot::new(rows).unwrap();
        prop_assert_eq!(snapshot.len(), raw_keys.len());

        // Duplicate address must be rejected.
        let first_byte = *raw_keys.iter().next().unwrap();
        let dup_rows = vec![
            QueryRow::new(addr(&[b"ns", &[first_byte]]), vec![1]),
            QueryRow::new(addr(&[b"ns", &[first_byte]]), vec![2]),
        ];
        prop_assert_eq!(ArraySnapshot::new(dup_rows).unwrap_err(), QueryError::DuplicateAddress);

        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-a", "ns-a");
        let other_scope = QueryScope::new("tenant-b", "ns-a");
        let query = ArrayQuery::new(addr(&[b"ns"]));

        // Zero page size is invalid.
        prop_assert_eq!(
            pager.first_page(&scope, &query, &snapshot, 0, None).unwrap_err(),
            QueryError::InvalidMaxItems
        );

        // Oversized cursor is rejected before decoding.
        let oversized = Cursor::from_string("a".repeat(MAX_CURSOR_LEN + 1));
        prop_assert_eq!(
            pager.next_page(&scope, &query, &snapshot, &oversized, page_size, None).unwrap_err(),
            QueryError::MalformedCursor
        );

        // Full pagination collects every row exactly once.
        let mut collected = Vec::new();
        let mut page = pager.first_page(&scope, &query, &snapshot, page_size, None).unwrap();
        if let Some(cur) = page.next_cursor() {
            prop_assert_eq!(
                pager.next_page(&other_scope, &query, &snapshot, cur, page_size, None).unwrap_err(),
                QueryError::CursorContextChanged
            );
        }
        loop {
            for row in page.rows() {
                collected.push(row.payload()[0]);
            }
            if let Some(cur) = page.next_cursor().cloned() {
                prop_assert!(page.truncated());
                page = pager.next_page(&scope, &query, &snapshot, &cur, page_size, None).unwrap();
            } else {
                prop_assert_eq!(page.terminal(), Some(TerminalReason::Completed));
                break;
            }
        }
        let expected: Vec<u8> = raw_keys.iter().copied().collect();
        collected.sort_unstable();
        prop_assert_eq!(collected, expected);

        // Pre-cancelled flag terminates with Cancelled.
        let cancel = CancelFlag::new();
        cancel.cancel();
        let cancelled = pager.first_page(&scope, &query, &snapshot, page_size, Some(&cancel)).unwrap();
        prop_assert_eq!(cancelled.terminal(), Some(TerminalReason::Cancelled));
        raw_keys.clear();
    }

    #[test]
    fn numeric_registry_admits_allowed_kinds_and_rejects_disallowed(val in any::<i64>()) {
        let ordered = NumericRegistry::new(NumericNamespacePolicy::ordered());
        let int_v = NumericValue::integer(BigInt::from_i64(val));
        let dec_v = NumericValue::decimal(&BigInt::from_i64(val), &BigInt::from_i64(-2));
        prop_assert!(ordered.admit(int_v.clone()).is_ok());
        prop_assert!(ordered.admit(dec_v.clone()).is_ok());

        let int_only = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            1 << KIND_INTEGER,
            NumericLimits {
                max_magnitude_bytes: DEFAULT_MAX_MAGNITUDE_BYTES,
            },
        ));
        prop_assert!(int_only.admit(int_v).is_ok());
        let err = int_only.admit(dec_v).unwrap_err();
        prop_assert_eq!(err.clone(), NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL });
        prop_assert_eq!(err.code(), "kind_not_allowed");
    }

    #[test]
    fn vector_envelope_pipeline_context_rejects_empty_or_pipe_segments(
        provider in "[a-z0-9_-]{1,12}",
        model in "[a-z0-9_-]{1,12}",
        model_rev in "[a-z0-9_-]{1,8}",
        prep_rev in "[a-z0-9_-]{1,8}",
        source_version in any::<u64>(),
    ) {
        let valid = PipelineIdentity {
            provider: provider.clone(),
            model: model.clone(),
            model_revision: model_rev.clone(),
            preprocess_revision: prep_rev.clone(),
        };
        let ctx = pipeline_context(&valid, source_version).unwrap();
        prop_assert_eq!(
            ctx,
            format!("v1|{provider}|{model}|{model_rev}|{prep_rev}|{source_version}")
        );

        let with_pipe = PipelineIdentity {
            provider: format!("{provider}|injected"),
            model,
            model_revision: model_rev,
            preprocess_revision: prep_rev,
        };
        prop_assert_eq!(pipeline_context(&with_pipe, source_version), None);
    }

    #[test]
    fn vector_job_queue_lifecycle_idempotency_and_verifier_guards(
        content_id in any::<[u8; 32]>(),
        idem_key in any::<[u8; 32]>(),
        vector_digest in any::<[u8; 32]>(),
        sig_bytes in any::<[u8; 32]>(),
        source_version in 1u64..100,
        max_attempts in 1u32..=4,
    ) {
        let pipeline = PipelineIdentity {
            provider: "local".to_owned(),
            model: "embed-v1".to_owned(),
            model_revision: "r1".to_owned(),
            preprocess_revision: "p1".to_owned(),
        };
        let mut queue = VectorJobQueue::new(max_attempts);
        let key = match queue.enqueue(content_id, source_version, pipeline.clone(), idem_key).unwrap() {
            EnqueueOutcome::Queued(k) => k,
            EnqueueOutcome::Duplicate(_) => prop_assert!(false, "first enqueue must be Queued"),
        };
        prop_assert_eq!(
            queue.enqueue(content_id, source_version, pipeline.clone(), idem_key).unwrap(),
            EnqueueOutcome::Duplicate(key.clone())
        );

        // Conflicting job under the same idempotency key fails.
        prop_assert_eq!(
            queue.enqueue(content_id, source_version + 1, pipeline.clone(), idem_key).unwrap_err(),
            VectorJobError::IdempotencyKeyConflict(idem_key)
        );

        queue.claim(&key).unwrap();
        let unsigned = DerivedArtifact {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
            vector_digest,
            signature: None,
        };
        prop_assert_eq!(
            queue.complete(&key, &unsigned, &StaticVerifier(true)).unwrap_err(),
            VectorJobError::UnsignedArtifact
        );

        let signed = DerivedArtifact {
            content_id,
            source_version,
            pipeline,
            vector_digest,
            signature: Some(ArtifactSignature {
                signer: "signer-a".to_owned(),
                signature: sig_bytes,
            }),
        };
        prop_assert_eq!(
            queue.complete(&key, &signed, &StaticVerifier(false)).unwrap_err(),
            VectorJobError::InvalidSignature
        );

        let outcome = queue.complete(&key, &signed, &StaticVerifier(true)).unwrap();
        { let __pa = matches!(outcome, IndexOutcome::Indexed(_)); prop_assert!(__pa); };
        prop_assert_eq!(queue.phase(&key), Some(JobPhase::Indexed));
        prop_assert_eq!(queue.vector_count(), 1);
    }
}
