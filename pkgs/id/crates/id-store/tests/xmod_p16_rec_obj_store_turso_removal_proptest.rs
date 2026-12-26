//! Phase 16 Part 4 cross-module property-based integration tests for
//! `recommendation_object`, `recommendation_store`, `recommendation_turso_store`,
//! and `removal_visibility` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::recommendation_object::{
    Candidate, PAGE_PAYLOAD_TYPE, RECOMMENDATION_PAGE_DOMAIN, ranked,
};
use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn arb_content_kind() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn arb_membership() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn arb_hide() -> impl Strategy<Value = HideDirective> {
    ("[a-z0-9_-]{1,20}", "[a-zA-Z0-9 _-]{1,40}")
        .prop_map(|(issued_by, reason)| HideDirective { issued_by, reason })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_recommendation_ranked_order_and_cutoff_invariants(
        entries in prop::collection::vec(("[a-z0-9]{1,8}", 0u64..10_000, 0u64..100), 0..=24),
        cutoff in 0u64..100u64,
    ) {
        prop_assert!(!PAGE_PAYLOAD_TYPE.is_empty());
        prop_assert!(!RECOMMENDATION_PAGE_DOMAIN.is_empty());

        let candidates: Vec<Candidate> = entries
            .into_iter()
            .map(|(id, score_micros, arrival_sequence)| Candidate {
                id,
                score_micros,
                arrival_sequence,
            })
            .collect();

        let out_a = ranked(&candidates, cutoff);
        let out_b = ranked(&candidates, cutoff);
        prop_assert_eq!(&out_a, &out_b);

        for item in &out_a {
            prop_assert!(item.arrival_sequence <= cutoff);
        }
        for pair in out_a.windows(2) {
            let lhs = &pair[0];
            let rhs = &pair[1];
            prop_assert!(
                lhs.score_micros > rhs.score_micros
                    || (lhs.score_micros == rhs.score_micros && lhs.id <= rhs.id)
            );
        }
    }

    #[test]
    fn prop_removal_visibility_policy_truth_table(
        kind in arb_content_kind(),
        membership in arb_membership(),
        hide in prop::option::of(arb_hide()),
    ) {
        // Current policy oracle (removal_visibility::RemovalVisibility::
        // visibility): a record built by `kept` is concurrent with the
        // removal, and it is hidden exactly when an explicit hide directive
        // is present; membership is recorded context and never decides.
        let mut record = RemovalVisibility::kept("content-1", kind, membership);
        record.hide = hide;
        let vis = record.visibility();
        if record.hide.is_some() {
            prop_assert_eq!(vis, Visibility::Hidden);
        } else {
            prop_assert_eq!(vis, Visibility::Visible);
        }
        prop_assert_eq!(record.is_visible(), record.hide.is_none());
    }
}
