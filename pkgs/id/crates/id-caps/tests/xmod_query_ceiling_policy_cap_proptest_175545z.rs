//! Cross-module property-based tests for `query_ceiling`, `query_policy`, and `query_cap`.
//!
//! Run telemetry: `Gemini` | `2026-12-23T17:55:45Z` (`2026-12-23T11:55:45-06:00`).

use std::collections::HashMap;

use id_caps::query_cap::{QueryCap, QueryPathCap};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_caps::query_policy::{ClassifiedGraphPolicy, QueryOrigin, QuerySensitivity};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Query, TermPattern, TriplePattern, Variable,
};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

struct FixedAuthority {
    allow: bool,
    generation: u64,
}

impl GraphReadPolicy for FixedAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn sample_query(graph_byte: u8) -> Option<Query> {
    let s = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    })
}

fn frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn classified_graph_policy_deny_wins_and_order_independent_generation(
        allow in any::<bool>(),
        auth_gen in any::<u64>(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        target_byte in 1u8..=8u8,
        entries in proptest::collection::vec((1u8..=8u8, arb_sensitivity()), 0..=8),
    ) {
        let mut map_fwd = HashMap::new();
        for &(g, s) in &entries {
            map_fwd.insert(LogicalGraphId::new([g; 32]), s);
        }
        let mut map_rev = HashMap::new();
        for &(g, s) in entries.iter().rev() {
            map_rev.entry(LogicalGraphId::new([g; 32])).or_insert(s);
        }

        let auth = FixedAuthority { allow, generation: auth_gen };
        let pol_fwd = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_fwd,
            clearance,
            origin,
        };
        let pol_rev = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_rev,
            clearance,
            origin,
        };

        let target = LogicalGraphId::new([target_byte; 32]);
        let eff_class = map_fwd
            .get(&target)
            .copied()
            .unwrap_or(QuerySensitivity::S2);
        let expected_read = allow
            && eff_class <= clearance
            && !(origin == QueryOrigin::Remote && eff_class == QuerySensitivity::S3);

        prop_assert_eq!(pol_fwd.may_read(&target), expected_read);
        prop_assert_eq!(pol_fwd.disclosure_profile(), DisclosureProfile::LowDisclosure);
        prop_assert_eq!(pol_fwd.authority_generation(), pol_rev.authority_generation());
    }

    #[test]
    fn ceiling_query_cap_attenuation_monotonicity_and_expiry(
        graph_byte in any::<u8>(),
        exp1 in 1u64..=1_000_000u64,
        exp2 in 1u64..=1_000_000u64,
        head1 in 0u64..=10_000u64,
        head2 in 0u64..=10_000u64,
        probe_head in 0u64..=10_000u64,
        now in 0u64..=1_000_000u64,
    ) {
        let Some(query) = sample_query(graph_byte) else {
            prop_assert!(false, "sample_query must construct valid Query");
            return Ok(());
        };
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let cap = CeilingQueryCap::issue(graph, &query, frontier(head1), exp1);

        prop_assert_eq!(cap.is_expired(now), now >= exp1);
        prop_assert_eq!(cap.admits(&frontier(probe_head)), probe_head <= head1);

        let att = cap.attenuate(exp2, frontier(head2));
        if exp2 > exp1 {
            prop_assert_eq!(
                att,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: exp1,
                    requested: exp2,
                })
            );
        } else if head2 > head1 {
            prop_assert_eq!(att, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            let Ok(child) = att else {
                prop_assert!(false, "valid attenuation must succeed");
                return Ok(());
            };
            prop_assert_eq!(child.graph, cap.graph);
            prop_assert_eq!(child.query_digest, cap.query_digest);
            // Attenuated cap never admits more than parent and never expires later.
            if child.admits(&frontier(probe_head)) {
                prop_assert!(cap.admits(&frontier(probe_head)));
            }
            if !child.is_expired(now) {
                prop_assert!(!cap.is_expired(now));
            }
        }
    }

    #[test]
    fn query_cap_and_path_cap_attenuation_and_expiry_parity(
        graph_byte in any::<u8>(),
        exp1 in 1u64..=1_000_000u64,
        exp2 in 1u64..=1_000_000u64,
        now in 0u64..=1_000_000u64,
    ) {
        let Some(query) = sample_query(graph_byte) else {
            prop_assert!(false, "sample_query must construct valid Query");
            return Ok(());
        };
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let cap = QueryCap::issue(graph, &query, Frontier([graph_byte; 32]), exp1);
        let path_cap = QueryPathCap::from_cap(&cap);

        prop_assert_eq!(cap.is_expired(now), now >= exp1);
        prop_assert_eq!(path_cap.is_expired(now), cap.is_expired(now));
        prop_assert!(path_cap.names(&query));

        let att = cap.attenuate(exp2);
        prop_assert_eq!(att.is_ok(), exp2 <= exp1);
        if let Ok(child) = att {
            prop_assert_eq!(child.graph, cap.graph);
            prop_assert_eq!(child.query_digest, cap.query_digest);
            prop_assert_eq!(child.is_expired(now), now >= exp2);
        }
    }
}
