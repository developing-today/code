#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::recommendation_object` (run 103417).
//!
//! Covers `ranked` cutoff filtering, deterministic score-descending / ID-ascending
//! tie-breaking, input permutation invariance, `page_at` exact pagination and
//! boundary error handling, and `RetentionClass` / constant stability.

use id_store::recommendation_object::{
    Candidate, MAX_CANDIDATES, MAX_PAGE_SIZE, PAGE_PAYLOAD_TYPE, PARENT_PAYLOAD_TYPE,
    RECOMMENDATION_PAGE_DOMAIN, RECOMMENDATION_PARENT_DOMAIN, RecommendationError, RetentionClass,
    page_at, ranked,
};
use proptest::prelude::*;

fn arb_candidate() -> impl Strategy<Value = Candidate> {
    ("[a-z]{1,8}", 0u64..10_000u64, 0u64..200u64).prop_map(
        |(id, score_micros, arrival_sequence)| Candidate {
            id,
            score_micros,
            arrival_sequence,
        },
    )
}

proptest! {
    #[test]
    fn prop_ranked_filters_by_cutoff_and_sorts_deterministically(
        candidates in proptest::collection::vec(arb_candidate(), 0..40),
        cutoff in 0u64..250u64,
    ) {
        let ordered = ranked(&candidates, cutoff);

        for item in &ordered {
            prop_assert!(item.arrival_sequence <= cutoff);
        }

        let expected_len = candidates
            .iter()
            .filter(|c| c.arrival_sequence <= cutoff)
            .count();
        prop_assert_eq!(ordered.len(), expected_len);

        for pair in ordered.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            prop_assert!(
                a.score_micros > b.score_micros
                    || (a.score_micros == b.score_micros && a.id <= b.id)
            );
        }

        let mut reversed = candidates;
        reversed.reverse();
        let ordered_rev = ranked(&reversed, cutoff);
        // Comparing (score_micros, id) pairs is permutation-invariant even if duplicate IDs appear.
        let keys_a: Vec<(u64, &str)> = ordered.iter().map(|c| (c.score_micros, c.id.as_str())).collect();
        let keys_b: Vec<(u64, &str)> = ordered_rev.iter().map(|c| (c.score_micros, c.id.as_str())).collect();
        prop_assert_eq!(keys_a, keys_b);
    }

    #[test]
    fn prop_page_at_reconstructs_full_ranked_list_without_gaps_or_overlap(
        candidates in proptest::collection::vec(arb_candidate(), 0..35),
        cutoff in 0u64..250u64,
        page_size in 1u64..=10u64,
    ) {
        let full = ranked(&candidates, cutoff);
        let mut collected = Vec::new();
        let mut position = 0u64;

        loop {
            let page = page_at(&candidates, cutoff, page_size, position).unwrap();
            prop_assert_eq!(page.position, position);
            prop_assert!(page.entries.len() <= usize::try_from(page_size).unwrap());
            collected.extend(page.entries.clone());

            if page.done {
                break;
            }
            prop_assert_eq!(page.entries.len(), usize::try_from(page_size).unwrap());
            position = position.saturating_add(page_size);
        }

        prop_assert_eq!(collected, full);
    }

    #[test]
    fn prop_page_at_rejects_zero_size_misaligned_and_past_end_positions(
        candidates in proptest::collection::vec(arb_candidate(), 0..20),
        cutoff in 0u64..250u64,
        page_size in 2u64..=8u64,
        misalign_rem in 1u64..8u64,
    ) {
        let zero_err = page_at(&candidates, cutoff, 0, 0);
        prop_assert_eq!(
            zero_err,
            Err(RecommendationError::Malformed("page size is zero"))
        );

        let full_len = u64::try_from(ranked(&candidates, cutoff).len()).unwrap();
        let bad_offset = misalign_rem % page_size;
        if bad_offset != 0 {
            prop_assert_eq!(
                page_at(&candidates, cutoff, page_size, bad_offset),
                Err(RecommendationError::InvalidPagePosition)
            );
        }

        let past_end = ((full_len / page_size) + 1) * page_size;
        prop_assert_eq!(
            page_at(&candidates, cutoff, page_size, past_end),
            Err(RecommendationError::InvalidPagePosition)
        );
    }
}

#[test]
fn recommendation_constants_and_retention_class_tokens_are_stable() {
    assert_eq!(RECOMMENDATION_PARENT_DOMAIN, "id/recommendation-parent/v1");
    assert_eq!(RECOMMENDATION_PAGE_DOMAIN, "id/recommendation-page/v1");
    assert_eq!(PARENT_PAYLOAD_TYPE, "recommendation-parent-v1");
    assert_eq!(PAGE_PAYLOAD_TYPE, "recommendation-page-v1");
    assert_eq!(MAX_CANDIDATES, 10_000);
    assert_eq!(MAX_PAGE_SIZE, 1_000);
    assert_eq!(RetentionClass::HotIntermediate.as_str(), "hot-intermediate");
    assert_eq!(RetentionClass::Comparison.as_str(), "comparison");
}
