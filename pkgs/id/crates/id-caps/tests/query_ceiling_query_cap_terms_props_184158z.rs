//! Property-based tests for `query_ceiling` and `query_cap_terms` invariants.
//!
//! Run tag: 184158z | Refs #4403, Refs #25105.

use id_caps::query_cap::QueryCap;
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadMode, TermsAttenuateError, freshness_narrows,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::cursor::Frontier as GraphFrontier;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::graph::read_freshness::FreshnessContract;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn graph_id(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

fn query_for_graph(byte: u8) -> Option<Query> {
    let var = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph_id(byte)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn feed_frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

fn other_frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("other"), InputFrontier::list(head_seq, 0))])
}

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn arb_freshness() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        any::<u64>().prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

proptest! {
    #[test]
    fn ceiling_cap_expiry_and_ttl_consistency(
        graph_byte in any::<u8>(),
        head_seq in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let Some(query) = query_for_graph(graph_byte) else {
            return Err(TestCaseError::fail("valid variable name 's' rejected"));
        };
        let cap = CeilingQueryCap::issue(graph_id(graph_byte), &query, feed_frontier(head_seq), expires_at);
        prop_assert!(cap.matches_query(&query));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        prop_assert_eq!(cap.remaining_ttl_secs(now) == 0, cap.is_expired(now));
    }

    #[test]
    fn ceiling_cap_admits_monotonic_and_attenuation_enforces_bounds(
        graph_byte in any::<u8>(),
        parent_seq in 0u64..10_000,
        child_seq in 0u64..10_000,
        parent_exp in 0u64..10_000,
        child_exp in 0u64..10_000,
        probe_seq in 0u64..10_000,
    ) {
        let Some(query) = query_for_graph(graph_byte) else {
            return Err(TestCaseError::fail("valid variable name 's' rejected"));
        };
        let parent = CeilingQueryCap::issue(
            graph_id(graph_byte),
            &query,
            feed_frontier(parent_seq),
            parent_exp,
        );
        prop_assert_eq!(parent.admits(&feed_frontier(probe_seq)), probe_seq <= parent_seq);
        prop_assert!(!parent.admits(&other_frontier(probe_seq)));

        let att = parent.attenuate(child_exp, feed_frontier(child_seq));
        if child_exp > parent_exp {
            prop_assert_eq!(
                att.clone(),
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: parent_exp,
                    requested: child_exp,
                })
            );
            if let Err(err) = att {
                prop_assert_eq!(err.code(), "cap_later_expiry");
            }
        } else if child_seq > parent_seq {
            prop_assert_eq!(att.clone(), Err(CeilingAttenuateError::RaisedCeiling));
            if let Err(err) = att {
                prop_assert_eq!(err.code(), "cap_raised_ceiling");
            }
        } else {
            let Ok(child) = att else {
                return Err(TestCaseError::fail("expected valid ceiling attenuation"));
            };
            prop_assert_eq!(child.graph, parent.graph);
            prop_assert_eq!(child.query_digest, parent.query_digest);
            prop_assert_eq!(child.expires_at, child_exp);
            // Any frontier admitted by child must also be admitted by parent.
            if child.admits(&feed_frontier(probe_seq)) {
                prop_assert!(parent.admits(&feed_frontier(probe_seq)));
            }
        }

        // Disjoint input frontier is always incomparable when expiry is valid.
        let incomp = parent.attenuate(parent_exp, other_frontier(child_seq));
        prop_assert_eq!(incomp.clone(), Err(CeilingAttenuateError::IncomparableCeiling));
        if let Err(err) = incomp {
            prop_assert_eq!(err.code(), "cap_incomparable_ceiling");
        }
    }

    #[test]
    fn read_mode_and_freshness_narrows_partial_order(
        a in arb_read_mode(),
        b in arb_read_mode(),
        c in arb_read_mode(),
        fa in arb_freshness(),
        fb in arb_freshness(),
        fc in arb_freshness(),
    ) {
        // ReadMode::covers is reflexive and transitive.
        prop_assert!(a.covers(a));
        if a.covers(b) && b.covers(c) {
            prop_assert!(a.covers(c));
        }
        if a.covers(b) && b.covers(a) {
            prop_assert_eq!(a, b);
        }

        // freshness_narrows is reflexive, transitive, and antisymmetric.
        prop_assert!(freshness_narrows(fa, fa));
        if freshness_narrows(fa, fb) && freshness_narrows(fb, fc) {
            prop_assert!(freshness_narrows(fa, fc));
        }
        if freshness_narrows(fa, fb) && freshness_narrows(fb, fa) {
            prop_assert_eq!(fa, fb);
        }
    }

    #[test]
    fn query_cap_terms_attenuation_enforces_all_axes(
        graph_byte in any::<u8>(),
        parent_exp in 0u64..10_000,
        child_exp in 0u64..10_000,
        parent_fresh in arb_freshness(),
        child_fresh in arb_freshness(),
        parent_mode in arb_read_mode(),
        child_mode in arb_read_mode(),
    ) {
        let Some(query) = query_for_graph(graph_byte) else {
            return Err(TestCaseError::fail("valid variable name 's' rejected"));
        };
        let cap = QueryCap::issue(graph_id(graph_byte), &query, GraphFrontier([0u8; 32]), parent_exp);
        let terms = QueryCapTerms::new(cap, "ns.alpha", parent_fresh, parent_mode);

        // Empty narrowing is an exact identity.
        let Ok(identity) = terms.attenuate(Narrowing::default()) else {
            return Err(TestCaseError::fail("default narrowing must succeed"));
        };
        prop_assert_eq!(&identity, &terms);

        let res = terms.attenuate(Narrowing {
            expires_at: Some(child_exp),
            freshness: Some(child_fresh),
            mode: Some(child_mode),
        });
        if child_exp > parent_exp {
            prop_assert!(matches!(res, Err(TermsAttenuateError::Expiry(_))), "expected Err(TermsAttenuateError::Expiry)");
        } else if !freshness_narrows(child_fresh, parent_fresh) {
            prop_assert_eq!(
                res,
                Err(TermsAttenuateError::LooserFreshness {
                    parent: parent_fresh,
                    requested: child_fresh,
                })
            );
        } else if !parent_mode.covers(child_mode) {
            prop_assert_eq!(res, Err(TermsAttenuateError::WiderMode));
        } else {
            let Ok(child) = res else {
                return Err(TestCaseError::fail("valid narrowing must succeed"));
            };
            prop_assert_eq!(child.namespace, "ns.alpha");
            prop_assert_eq!(child.cap.expires_at, child_exp);
            prop_assert_eq!(child.freshness, child_fresh);
            prop_assert_eq!(child.mode, child_mode);
        }
    }
}
