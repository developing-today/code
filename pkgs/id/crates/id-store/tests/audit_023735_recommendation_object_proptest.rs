//! Property-based tests for `id_store::recommendation_object` deterministic
//! ranking, cutoff filtering, pagination partitioning, parent-spec payload
//! uniqueness, and retention policy TTL invariants
//! (Refs #10173, #9140, #9084, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::recommendation_object::{
    Candidate, ParentSpec, RecommendationError, RetentionClass, RetentionPolicy, page_at, ranked,
};
use proptest::prelude::*;

fn arb_candidate() -> impl Strategy<Value = Candidate> {
    ("[a-z][a-z0-9_-]{0,15}", any::<u64>(), 0u64..100).prop_map(
        |(id, score_micros, arrival_sequence)| Candidate {
            id,
            score_micros,
            arrival_sequence,
        },
    )
}

fn arb_unique_candidates(max_len: usize) -> impl Strategy<Value = Vec<Candidate>> {
    prop::collection::vec(arb_candidate(), 0..=max_len).prop_map(|cands| {
        let mut seen = BTreeSet::new();
        cands
            .into_iter()
            .filter(|c| seen.insert(c.id.clone()))
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ranked_is_permutation_invariant_and_ordered_score_desc_id_asc(
        candidates in arb_unique_candidates(32),
        cutoff in 0u64..100,
    ) {
        let forward = ranked(&candidates, cutoff);
        let mut reversed_input = candidates;
        reversed_input.reverse();
        let backward = ranked(&reversed_input, cutoff);

        prop_assert_eq!(&forward, &backward);

        for cand in &forward {
            prop_assert!(cand.arrival_sequence <= cutoff);
        }
        for pair in forward.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            prop_assert!(
                a.score_micros > b.score_micros
                    || (a.score_micros == b.score_micros && a.id <= b.id)
            );
        }
    }

    #[test]
    fn page_at_partitions_ranked_results_and_rejects_invalid_positions(
        candidates in arb_unique_candidates(32),
        cutoff in 0u64..100,
        page_size in 1u64..=10,
    ) {
        let expected = ranked(&candidates, cutoff);
        let total = u64::try_from(expected.len()).unwrap();

        // Zero page size must fail with Malformed.
        prop_assert!(matches!(
            page_at(&candidates, cutoff, 0, 0),
            Err(RecommendationError::Malformed(_))
        ));

        // Walk all pages from 0 and verify exact concatenation.
        let mut collected = Vec::new();
        let mut pos = 0u64;
        loop {
            let page = page_at(&candidates, cutoff, page_size, pos).expect("valid page");
            prop_assert_eq!(page.position, pos);
            prop_assert!(u64::try_from(page.entries.len()).unwrap() <= page_size);
            collected.extend(page.entries);
            if page.done {
                break;
            }
            pos = pos.saturating_add(page_size);
        }
        prop_assert_eq!(collected, expected);

        // Non-multiple position must be rejected when page_size >= 2 and total >= 1.
        if page_size >= 2 && total >= 1 {
            prop_assert_eq!(
                page_at(&candidates, cutoff, page_size, 1),
                Err(RecommendationError::InvalidPagePosition)
            );
        }

        // Position strictly beyond total must be rejected.
        let past_end = ((total / page_size) + 1) * page_size;
        if past_end > total {
            prop_assert_eq!(
                page_at(&candidates, cutoff, page_size, past_end),
                Err(RecommendationError::InvalidPagePosition)
            );
        }
    }

    #[test]
    fn parent_spec_payload_is_deterministic_and_rejects_duplicate_candidates(
        candidates in arb_unique_candidates(16),
        cutoff in 0u64..100,
        page_size in 1u64..=10,
        created_at in any::<u64>(),
    ) {
        let spec = ParentSpec {
            tenant: "tenant-alpha".to_owned(),
            subject: "subject-1".to_owned(),
            input_ref: "hist-001".to_owned(),
            algorithm: "ranker-v1".to_owned(),
            model_version: "2026.12".to_owned(),
            created_at,
            cutoff_sequence: cutoff,
            page_size,
            candidates: candidates.clone(),
            provenance: "proptest-audit".to_owned(),
            retention: RetentionClass::HotIntermediate,
        };
        let bytes_a = spec.payload().expect("valid spec payload");
        let bytes_b = spec.payload().expect("deterministic spec payload");
        prop_assert_eq!(bytes_a, bytes_b);

        if let Some(first) = candidates.first().cloned() {
            let mut dup_spec = spec;
            dup_spec.candidates.push(first);
            prop_assert_eq!(dup_spec.payload(), Err(RecommendationError::DuplicateCandidate));
        }
    }

    #[test]
    fn retention_policy_ttl_matches_configured_class(
        hot_ttl in any::<u64>(),
        comp_ttl in any::<u64>(),
        hist_ttl in any::<u64>(),
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: hot_ttl,
            comparison_ttl: comp_ttl,
            history_ttl: hist_ttl,
        };
        prop_assert_eq!(policy.ttl(RetentionClass::HotIntermediate), hot_ttl);
        prop_assert_eq!(policy.ttl(RetentionClass::Comparison), comp_ttl);
        prop_assert_eq!(policy.ttl(RetentionClass::History), hist_ttl);
        prop_assert_ne!(
            RetentionClass::HotIntermediate.as_str(),
            RetentionClass::Comparison.as_str()
        );
    }
}
