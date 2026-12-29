#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `recommendation_object`,
//! `recommendation_store`, `recommendation_turso_store`, and `array_query`.

use id_store::array_query::{
    ArraySnapshot, MAX_CURSOR_LEN, QueryScope, SORT_PROFILE, TerminalReason,
};
use id_store::recommendation_object::{
    Candidate, MAX_CANDIDATES, MAX_PAGE_SIZE, PAGE_PAYLOAD_TYPE, PARENT_PAYLOAD_TYPE,
    RECOMMENDATION_PAGE_DOMAIN, RECOMMENDATION_PARENT_DOMAIN, RecommendationError, RetentionClass,
    page_at, ranked,
};
use id_store::recommendation_store::{IdempotencyKey, MemoryBackend, RECORD_SCHEMA};
use proptest::prelude::*;

fn arb_candidate() -> impl Strategy<Value = Candidate> {
    ("[a-z0-9_-]{1,12}", 0u64..=10_000, 0u64..=100).prop_map(
        |(id, score_micros, arrival_sequence)| Candidate {
            id,
            score_micros,
            arrival_sequence,
        },
    )
}

proptest! {
    #[test]
    fn ranked_filters_by_cutoff_and_orders_score_desc_then_id_asc(
        candidates in prop::collection::vec(arb_candidate(), 0..=32),
        cutoff in 0u64..=100,
    ) {
        let ordered = ranked(&candidates, cutoff);
        let expected_count = candidates
            .iter()
            .filter(|c| c.arrival_sequence <= cutoff)
            .count();
        prop_assert_eq!(ordered.len(), expected_count);

        for c in &ordered {
            prop_assert!(c.arrival_sequence <= cutoff);
        }
        for pair in ordered.windows(2) {
            prop_assert!(
                pair[0].score_micros > pair[1].score_micros
                    || (pair[0].score_micros == pair[1].score_micros && pair[0].id <= pair[1].id)
            );
        }
    }

    #[test]
    fn page_at_partitions_ranked_candidates_without_loss_or_duplication(
        candidates in prop::collection::vec(arb_candidate(), 0..=32),
        cutoff in 0u64..=100,
        page_size in 1u64..=8,
    ) {
        let full = ranked(&candidates, cutoff);
        let mut collected = Vec::new();
        let mut pos = 0u64;

        loop {
            let page = page_at(&candidates, cutoff, page_size, pos).unwrap();
            prop_assert_eq!(page.position, pos);
            prop_assert!(u64::try_from(page.entries.len()).unwrap() <= page_size);
            collected.extend(page.entries.clone());
            if page.done {
                break;
            }
            pos += page_size;
        }

        prop_assert_eq!(collected, full);
        prop_assert_eq!(
            page_at(&candidates, cutoff, 0, 0),
            Err(RecommendationError::Malformed("page size is zero"))
        );
    }

    #[test]
    fn page_at_rejects_unaligned_and_past_end_positions(
        candidates in prop::collection::vec(arb_candidate(), 1..=16),
        cutoff in 0u64..=100,
        page_size in 2u64..=8,
    ) {
        let total = u64::try_from(ranked(&candidates, cutoff).len()).unwrap();
        // Unaligned position (1 is never a multiple of page_size >= 2).
        prop_assert_eq!(
            page_at(&candidates, cutoff, page_size, 1),
            Err(RecommendationError::InvalidPagePosition)
        );
        // Past-end aligned position.
        let past_end = ((total / page_size) + 1) * page_size;
        prop_assert_eq!(
            page_at(&candidates, cutoff, page_size, past_end),
            Err(RecommendationError::InvalidPagePosition)
        );
    }

    #[test]
    fn memory_backend_overwrite_and_query_scope_preserve_fields(
        tenant in "[a-z0-9_-]{1,24}",
        namespace in "[a-z0-9_-]{1,24}",
        entries in prop::collection::vec(("[a-z0-9/._-]{1,24}", prop::collection::vec(any::<u8>(), 0..=32)), 0..=16),
    ) {
        let scope = QueryScope::new(tenant.clone(), namespace.clone());
        prop_assert_eq!(scope.tenant(), tenant.as_str());
        prop_assert_eq!(scope.namespace(), namespace.as_str());

        let mut backend = MemoryBackend::new();
        prop_assert!(backend.is_empty());
        let mut expected_keys = std::collections::BTreeSet::new();
        for (k, v) in entries {
            expected_keys.insert(k.clone());
            backend.overwrite(&k, v);
        }
        prop_assert_eq!(backend.len(), expected_keys.len());
        prop_assert_eq!(backend.is_empty(), expected_keys.is_empty());

        let key = IdempotencyKey(format!("{tenant}:{namespace}"));
        prop_assert_eq!(key.0, format!("{tenant}:{namespace}"));
    }
}

#[test]
fn recommendation_and_array_query_constants_and_empty_snapshot_contract() {
    assert_eq!(RECOMMENDATION_PARENT_DOMAIN, "id/recommendation-parent/v1");
    assert_eq!(RECOMMENDATION_PAGE_DOMAIN, "id/recommendation-page/v1");
    assert_eq!(PARENT_PAYLOAD_TYPE, "recommendation-parent-v1");
    assert_eq!(PAGE_PAYLOAD_TYPE, "recommendation-page-v1");
    assert_eq!(RECORD_SCHEMA, "id/recommendation-store-record/v1");
    assert_eq!(MAX_CANDIDATES, 10_000);
    assert_eq!(MAX_PAGE_SIZE, 1_000);
    assert_eq!(SORT_PROFILE, "address-asc/v1");
    assert_eq!(MAX_CURSOR_LEN, 32_768);

    assert_eq!(RetentionClass::HotIntermediate.as_str(), "hot-intermediate");
    assert_eq!(RetentionClass::Comparison.as_str(), "comparison");
    assert_ne!(TerminalReason::Completed, TerminalReason::Cancelled);

    let snap_a = ArraySnapshot::new(Vec::new()).unwrap();
    let snap_b = ArraySnapshot::new(Vec::new()).unwrap();
    assert!(snap_a.is_empty());
    assert_eq!(snap_a.len(), 0);
    assert!(snap_a.rows().is_empty());
    assert_eq!(snap_a.token(), snap_b.token());
    assert_eq!(snap_a.token().to_hex().len(), 64);
}
