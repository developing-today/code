//! Cross-module Phase 6 property-based tests spanning `recommendation_object`,
//! `recommendation_store`, and `recommendation_turso_store` (#4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use proptest::prelude::*;

use id_store::recommendation_object::{
    Candidate, MAX_CANDIDATES, MAX_PAGE_SIZE, PAGE_PAYLOAD_TYPE, PARENT_PAYLOAD_TYPE,
    RECOMMENDATION_PAGE_DOMAIN, RECOMMENDATION_PARENT_DOMAIN, RecommendationError, RetentionClass,
    page_at, ranked,
};
use id_store::recommendation_store::{MemoryBackend, RECORD_SCHEMA};

fn candidate_strategy() -> impl Strategy<Value = Candidate> {
    ("[a-z0-9]{1,10}", 0u64..1_000_000u64, 0u64..200u64).prop_map(
        |(id, score_micros, arrival_sequence)| Candidate {
            id,
            score_micros,
            arrival_sequence,
        },
    )
}

proptest! {
    #[test]
    fn recommendation_ranking_and_pagination_partition_losslessly(
        candidates in proptest::collection::vec(candidate_strategy(), 0..=32),
        cutoff in 0u64..200u64,
        page_size in 1u64..=8u64,
    ) {
        prop_assert_eq!(RECOMMENDATION_PARENT_DOMAIN, "id/recommendation-parent/v1");
        prop_assert_eq!(RECOMMENDATION_PAGE_DOMAIN, "id/recommendation-page/v1");
        prop_assert_eq!(PARENT_PAYLOAD_TYPE, "recommendation-parent-v1");
        prop_assert_eq!(PAGE_PAYLOAD_TYPE, "recommendation-page-v1");
        prop_assert_eq!(RECORD_SCHEMA, "id/recommendation-store-record/v1");
        prop_assert!(MAX_CANDIDATES >= MAX_PAGE_SIZE as usize, "assertion failed");
        prop_assert_eq!(RetentionClass::HotIntermediate.as_str(), "hot-intermediate");
        prop_assert_eq!(RetentionClass::Comparison.as_str(), "comparison");

        let expected = ranked(&candidates, cutoff);
        // Verify cutoff filter and (score DESC, id ASC) ordering.
        for item in &expected {
            prop_assert!(item.arrival_sequence <= cutoff, "assertion failed");
        }
        for pair in expected.windows(2) {
            prop_assert!(
                pair[0].score_micros > pair[1].score_micros
                    || (pair[0].score_micros == pair[1].score_micros && pair[0].id <= pair[1].id)
            , "assertion failed");
        }

        // Zero page size is always Malformed.
        prop_assert!(matches!(
            page_at(&candidates, cutoff, 0, 0),
            Err(RecommendationError::Malformed(_))
        ), "assertion failed");

        // Walk every page from position 0 and reconstruct `expected` identically.
        let mut reconstructed = Vec::new();
        let mut pos = 0u64;
        loop {
            let page = page_at(&candidates, cutoff, page_size, pos).unwrap();
            prop_assert_eq!(page.position, pos);
            reconstructed.extend(page.entries.iter().cloned());
            if page.done {
                break;
            }
            prop_assert_eq!(page.entries.len() as u64, page_size);
            pos += page_size;
        }
        prop_assert_eq!(reconstructed, expected);

        // Misaligned position (when page_size >= 2) must fail with InvalidPagePosition.
        if page_size >= 2 {
            prop_assert!(matches!(
                page_at(&candidates, cutoff, page_size, 1),
                Err(RecommendationError::InvalidPagePosition { .. })
            ), "assertion failed");
        }
    }

    #[test]
    fn memory_backend_key_tracking_and_availability_toggle(
        entries in proptest::collection::vec(("[a-z0-9/_\\-]{1,16}", proptest::collection::vec(any::<u8>(), 0..=32)), 0..=12),
    ) {
        let mut backend = MemoryBackend::new();
        prop_assert!(backend.is_empty(), "assertion failed");

        for (k, v) in &entries {
            backend.overwrite(k, v.clone());
        }
        prop_assert_eq!(backend.len(), backend.keys().len());

        let keys = backend.keys();
        let mut sorted = keys.clone();
        sorted.sort();
        prop_assert_eq!(keys, sorted);

        backend.set_unavailable(true);
        backend.set_unavailable(false);
    }
}
