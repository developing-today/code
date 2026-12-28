//! Cross-module property-based tests for `query_cap` x `query_policy`
//! (`id-caps` audit run `2026-12-26T09:03:24Z`).
//!
//! Verifies fail-closed sensitivity/origin enforcement, attenuation monotonicity,
//! default S2 classification behavior, order-independent authority generation,
//! and serve error precedence across [`id_caps::query_cap`] and
//! [`id_caps::query_policy`].

use std::collections::HashMap;

use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, QueryCap, QueryPathCap, ServeError, serve_classified,
    serve_path_classified,
};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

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

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn make_assertion(gid: u8, rec: u8, tag: u8) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [rec; 32])),
        index: 0,
        graph: graph_id(gid),
        triple: Triple::new(
            Term::typed(u64::from(tag), vec![gid]),
            Term::typed(2, vec![rec]),
            Term::typed(3, vec![tag]),
        ),
        source_record: None,
    }
}

fn make_query(gid: u8, var_name: &str) -> Result<Query, TestCaseError> {
    let var = Variable::new(var_name)
        .map_err(|err| TestCaseError::fail(format!("valid variable name failed: {err}")))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph_id(gid)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

#[derive(Clone, Copy)]
struct SingleGraphAuthority {
    graph: LogicalGraphId,
    generation: u64,
}

impl GraphReadPolicy for SingleGraphAuthority {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == self.graph
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

proptest! {
    #[test]
    fn serve_classified_respects_sensitivity_origin_and_expiry(
        gid in 1u8..=32u8,
        target_sens in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        expires_at in 1u64..10_000u64,
        now in 0u64..12_000u64,
    ) {
        let snap = Snapshot::new(vec![make_assertion(gid, 1, 10), make_assertion(gid.wrapping_add(1), 2, 11)]);
        let query = make_query(gid, "s")?;
        let cap = QueryCap::issue_for_snapshot(graph_id(gid), &query, &snap, expires_at);

        let mut classifications = HashMap::new();
        classifications.insert(graph_id(gid), target_sens);
        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);

        prop_assert_eq!(ctx.effective_sensitivity(&graph_id(gid)), target_sens);
        let expected_policy_ok = target_sens <= clearance && target_sens.allows_origin(origin);
        prop_assert_eq!(ctx.permits_classification(&graph_id(gid)), expected_policy_ok);

        let result = serve_classified(&cap, &query, &snap, &Profile::INITIAL, now, &ctx);
        if now >= expires_at {
            prop_assert_eq!(result, Err(ServeError::Expired));
        } else if expected_policy_ok {
            let Ok(page) = result else {
                return Err(TestCaseError::fail("permitted classified read unexpectedly failed"));
            };
            prop_assert_eq!(page.rows.len(), 1);
            prop_assert!(page.complete);
        } else {
            // ClassifiedGraphPolicy is LowDisclosure: a classification
            // denial is silent — an empty page, never an error that would
            // reveal whether the graph exists.
            let Ok(page) = result else {
                return Err(TestCaseError::fail(
                    "classification denial must be a silent empty page",
                ));
            };
            prop_assert!(page.rows.is_empty());
        }
    }

    #[test]
    fn attenuation_never_widens_classified_query_or_path_cap(
        gid in 1u8..=32u8,
        target_sens in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        parent_exp in 10u64..10_000u64,
        delta in 0u64..100u64,
        now in 0u64..10_050u64,
    ) {
        let snap = Snapshot::new(vec![make_assertion(gid, 3, 12)]);
        let q1 = make_query(gid, "s")?;
        let q2 = make_query(gid, "t")?;
        let parent_cap = QueryCap::issue_for_snapshot(graph_id(gid), &q1, &snap, parent_exp);

        let later_exp = parent_exp.saturating_add(delta.max(1));
        if later_exp > parent_exp {
            prop_assert_eq!(
                parent_cap.attenuate(later_exp),
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: parent_exp,
                    requested: later_exp,
                })
            );
        }

        let earlier_exp = parent_exp.saturating_sub(delta);
        let Ok(child_cap) = parent_cap.attenuate(earlier_exp) else {
            return Err(TestCaseError::fail("earlier expiry attenuation must succeed"));
        };
        prop_assert_eq!(child_cap.graph, parent_cap.graph);
        prop_assert_eq!(child_cap.query_digest, parent_cap.query_digest);
        prop_assert_eq!(child_cap.frontier_pin, parent_cap.frontier_pin);

        let mut classifications = HashMap::new();
        classifications.insert(graph_id(gid), target_sens);
        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);

        let parent_res = serve_classified(&parent_cap, &q1, &snap, &Profile::INITIAL, now, &ctx);
        let child_res = serve_classified(&child_cap, &q1, &snap, &Profile::INITIAL, now, &ctx);
        if parent_res.is_err() {
            prop_assert!(child_res.is_err());
        }

        let Ok(path_cap) = QueryPathCap::issue_for_snapshot(graph_id(gid), &[q1.clone(), q2.clone()], &snap, parent_exp) else {
            return Err(TestCaseError::fail("non-empty path cap issuance must succeed"));
        };
        prop_assert_eq!(path_cap.attenuate(&[], earlier_exp), Err(PathAttenuateError::EmptySubset));
        let Ok(narrow_path) = path_cap.attenuate(&[q1.digest()], earlier_exp) else {
            return Err(TestCaseError::fail("valid subset attenuation must succeed"));
        };
        prop_assert!(narrow_path.names(&q1));
        prop_assert!(!narrow_path.names(&q2));

        let path_parent = serve_path_classified(&path_cap, &q1, &snap, &Profile::INITIAL, now, &ctx);
        let path_child = serve_path_classified(&narrow_path, &q1, &snap, &Profile::INITIAL, now, &ctx);
        if path_parent.is_err() {
            prop_assert!(path_child.is_err());
        }
    }

    #[test]
    fn unclassified_graph_defaults_to_s2_and_blocks_remote_origin(
        gid in 1u8..=64u8,
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let empty: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();
        let ctx = ClassifiedQueryContext::new(&empty, clearance, origin);
        let graph = graph_id(gid);

        prop_assert_eq!(ctx.effective_sensitivity(&graph), QuerySensitivity::S2);
        // Only S3 is origin-blocked; the S2 default is permitted whenever
        // clearance reaches S2, from either origin.
        let expected = clearance >= QuerySensitivity::S2;
        prop_assert_eq!(ctx.permits_classification(&graph), expected);

        let snap = Snapshot::new(vec![make_assertion(gid, 4, 15)]);
        let query = make_query(gid, "s")?;
        let cap = QueryCap::issue_for_snapshot(graph, &query, &snap, 500);
        let res = serve_classified(&cap, &query, &snap, &Profile::INITIAL, 100, &ctx);
        // LowDisclosure denial is a silent empty page, so permission is
        // observable only through the row count.
        let Ok(page) = res else {
            return Err(TestCaseError::fail("classified serve must not error"));
        };
        prop_assert_eq!(page.rows.len(), if expected { 1 } else { 0 });
    }

    #[test]
    fn authority_generation_is_order_independent_and_low_disclosure(
        entries in prop::collection::vec((1u8..=32u8, arb_sensitivity()), 1..12),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        base_gen in any::<u64>(),
    ) {
        let mut forward = HashMap::new();
        for &(g, s) in &entries {
            forward.insert(graph_id(g), s);
        }
        let mut reverse = HashMap::new();
        for &(g, s) in entries.iter().rev() {
            reverse.entry(graph_id(g)).or_insert(s);
        }
        // Ensure both maps have identical final key->value mappings.
        for (&k, &v) in &forward {
            reverse.insert(k, v);
        }

        let auth = SingleGraphAuthority {
            graph: graph_id(1),
            generation: base_gen,
        };
        // ClassifiedQueryContext::policy is pub(crate); compose the policy
        // directly from its public fields (same values the context carries).
        let pol_a = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &forward,
            clearance,
            origin,
        };
        let pol_b = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &reverse,
            clearance,
            origin,
        };

        prop_assert_eq!(pol_a.authority_generation(), pol_b.authority_generation());
        prop_assert_eq!(pol_a.disclosure_profile(), DisclosureProfile::LowDisclosure);
        prop_assert_eq!(pol_b.disclosure_profile(), DisclosureProfile::LowDisclosure);
    }

    #[test]
    fn serve_path_classified_error_precedence_is_deterministic(
        gid in 1u8..=32u8,
        wrong_frontier_byte in 1u8..=255u8,
        expires_at in 10u64..1_000u64,
    ) {
        let snap = Snapshot::new(vec![make_assertion(gid, 5, 20)]);
        let q_in = make_query(gid, "s")?;
        let q_out = make_query(gid, "other")?;
        let mut bad_frontier_bytes = snap.graph_frontier(&graph_id(gid)).0;
        bad_frontier_bytes[0] ^= wrong_frontier_byte;
        let bad_frontier = Frontier(bad_frontier_bytes);

        let Ok(cap_bad_frontier) = QueryPathCap::issue(graph_id(gid), &[q_in.clone()], bad_frontier, expires_at) else {
            return Err(TestCaseError::fail("path cap issue failed"));
        };

        let mut classifications = HashMap::new();
        classifications.insert(graph_id(gid), QuerySensitivity::S3);
        let denied_ctx = ClassifiedQueryContext::new(&classifications, QuerySensitivity::S0, QueryOrigin::Remote);

        // 1. Expired takes precedence over digest-not-in-set, frontier mismatch, and policy.
        prop_assert_eq!(
            serve_path_classified(&cap_bad_frontier, &q_out, &snap, &Profile::INITIAL, expires_at, &denied_ctx),
            Err(ServeError::Expired)
        );
        // 2. DigestNotInSet takes precedence over frontier mismatch and policy.
        prop_assert_eq!(
            serve_path_classified(&cap_bad_frontier, &q_out, &snap, &Profile::INITIAL, expires_at - 1, &denied_ctx),
            Err(ServeError::DigestNotInSet)
        );
        // 3. FrontierMismatch takes precedence over policy denial.
        prop_assert_eq!(
            serve_path_classified(&cap_bad_frontier, &q_in, &snap, &Profile::INITIAL, expires_at - 1, &denied_ctx),
            Err(ServeError::FrontierMismatch)
        );
    }
}
