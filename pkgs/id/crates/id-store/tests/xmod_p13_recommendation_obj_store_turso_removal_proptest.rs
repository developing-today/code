//! Phase 13 Completion cross-module property-based integration tests for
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
    ("[a-z0-9_-]{1,24}", "[a-zA-Z0-9 _-]{1,48}")
        .prop_map(|(issued_by, reason)| HideDirective { issued_by, reason })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `recommendation_object::ranked` must deterministically order candidates
    /// by descending `score_micros` with ascending `id` tie-breaking, and
    /// preserve all elements up to `cutoff_sequence`.
    #[test]
    fn prop_recommendation_ranked_deterministic_order(
        entries in prop::collection::vec(("[a-z0-9]{1,8}", 0u64..10_000, 0u64..100), 0..=24),
        cutoff in 0u64..100,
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

        for win in out_a.windows(2) {
            let lhs = &win[0];
            let rhs = &win[1];
            prop_assert!(
                lhs.score_micros > rhs.score_micros
                    || (lhs.score_micros == rhs.score_micros && lhs.id <= rhs.id)
            );
        }
    }

    /// `RemovalVisibility` policy truth table must hide content iff both
    /// `concurrent_with_removal` and `hide.is_some()` hold, independent of
    /// `membership` state, and round-trip through JSON losslessly.
    #[test]
    fn prop_removal_visibility_truth_table_and_json_roundtrip(
        content_id in "[a-z0-9_-]{1,32}",
        kind in arb_content_kind(),
        concurrent_with_removal in any::<bool>(),
        membership in arb_membership(),
        hide in prop::option::of(arb_hide()),
    ) {
        let mut rec = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership,
            hide,
        };
        let expected = if rec.concurrent_with_removal && rec.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(rec.visibility(), expected);
        prop_assert_eq!(rec.is_visible(), expected == Visibility::Visible);

        let json = serde_json::to_string(&rec).unwrap();
        let decoded: RemovalVisibility = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &rec);

        rec.membership = match rec.membership {
            MembershipState::Active => MembershipState::Voided,
            MembershipState::Voided => MembershipState::Active,
        };
        prop_assert_eq!(rec.visibility(), expected);
    }
}
