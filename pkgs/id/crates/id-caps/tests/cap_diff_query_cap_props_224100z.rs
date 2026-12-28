//! Property-based tests for `cap_diff` and `query_cap` invariants.
//!
//! Run tag: `224100z` | Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::query_cap::{AttenuateError, PathIssueError, QueryCap, QueryPathCap};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn arb_class() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("files.read"),
        Just("files.write"),
        Just("network.fetch"),
        Just("audio.mic"),
        Just("camera.video"),
        Just("clipboard.read"),
        Just("clipboard.write"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn cap_diff_reflexivity_monotonicity_and_uncomputable_fail_closed(
        baseline_vec in prop::collection::vec(arb_class(), 0..5),
        new_vec in prop::collection::vec(arb_class(), 0..5),
    ) {
        let baseline: BTreeSet<&str> = baseline_vec.into_iter().collect();
        let new_set: BTreeSet<&str> = new_vec.into_iter().collect();

        // Reflexive subsumption and silent self-comparison.
        for &c in &baseline {
            prop_assert!(subsumes(c, c));
            prop_assert!(covered_by(&baseline, c));
        }
        let self_diff = compare(&baseline, &baseline);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        // Comparing against a superset baseline never introduces new uncovered classes.
        let mut superset = baseline.clone();
        superset.extend(new_set.iter().copied());
        let sup_diff = compare(&superset, &new_set);
        prop_assert!(sup_diff.is_silent());

        // maximal_classes is a subset of input and preserves coverage.
        let max_b = maximal_classes(&baseline);
        for &c in &max_b {
            prop_assert!(baseline.contains(c));
        }
        for &c in &baseline {
            prop_assert!(covered_by(&max_b, c));
        }

        // compare output is sorted and deduplicated.
        let diff = compare(&baseline, &new_set);
        prop_assert_eq!(diff.triggers(), !diff.is_silent());
        for pair in diff.new_classes.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // uncomputable_diff always triggers and reports unknown.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
    }

    #[test]
    fn query_cap_expiry_and_attenuation_monotonicity(
        graph_byte in any::<u8>(),
        expires_at in 100u64..100_000u64,
        delta in 1u64..100u64,
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let Ok(var_s) = Variable::new("s") else {
            return Err(TestCaseError::fail("valid variable name failed"));
        };
        let query = Query {
            patterns: vec![TriplePattern {
                graph: Some(graph),
                subject: Some(TermPattern::Var(var_s.clone())),
                predicate: None,
                object: None,
            }],
            projection: vec![var_s],
            limit: None,
            cursor: None,
        };
        let frontier = Frontier::default();
        let cap = QueryCap::issue(graph, &query, frontier.clone(), expires_at);

        // Expiry boundary: not expired before expires_at, expired at and after expires_at.
        prop_assert!(!cap.is_expired(expires_at - 1));
        prop_assert!(cap.is_expired(expires_at));
        prop_assert!(cap.is_expired(expires_at.saturating_add(delta)));

        // Attenuating to an earlier or equal expiry succeeds.
        let earlier = expires_at - delta.min(expires_at);
        let Ok(attenuated) = cap.attenuate(earlier) else {
            return Err(TestCaseError::fail("earlier attenuation failed"));
        };
        prop_assert!(attenuated.is_expired(earlier));

        // Attenuating to a later expiry is refused with LaterExpiry.
        let later = expires_at.saturating_add(delta);
        prop_assert_eq!(
            cap.attenuate(later),
            Err(AttenuateError::LaterExpiry {
                cap_expires_at: expires_at,
                requested: later,
            })
        );

        // QueryPathCap refuses empty query sets and accepts from_cap.
        prop_assert_eq!(
            QueryPathCap::issue(graph, &[], frontier, expires_at),
            Err(PathIssueError::EmptyPathSet)
        );
        let path_cap = QueryPathCap::from_cap(&cap);
        prop_assert!(path_cap.names(&query));
        prop_assert!(!path_cap.is_expired(expires_at - 1));
        prop_assert!(path_cap.is_expired(expires_at));
    }
}
