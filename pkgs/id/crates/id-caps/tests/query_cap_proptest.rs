#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap};

use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
    serve_classified, serve_path, serve_path_classified,
};
use id_caps::query_policy::{ClassifiedQueryContext, QueryOrigin, QuerySensitivity};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn graph(id: u8) -> LogicalGraphId {
    LogicalGraphId::new([id; 32])
}

fn assertion(graph_id: u8, record_id: u8, val: u8) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [record_id; 32],
        )),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![val]),
            Term::typed(2, vec![val.wrapping_add(1)]),
            Term::typed(3, vec![val.wrapping_add(2)]),
        ),
        source_record: None,
    }
}

fn query_for(graph_id: u8, var_name: &str) -> Query {
    let var = Variable::new(var_name).unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn query_cap_attenuation_monotonicity_and_expiry_boundary(
        g_id in any::<u8>(),
        expires_at in any::<u64>(),
        req_expiry in any::<u64>(),
        now in any::<u64>(),
    ) {
        let snap = Snapshot::new(vec![assertion(g_id, 1, 10)]);
        let q = query_for(g_id, "s");
        let cap = QueryCap::issue_for_snapshot(graph(g_id), &q, &snap, expires_at);

        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        match cap.attenuate(req_expiry) {
            Ok(narrow) => {
                prop_assert!(req_expiry <= expires_at);
                prop_assert_eq!(narrow.graph, cap.graph);
                prop_assert_eq!(narrow.query_digest, cap.query_digest);
                prop_assert_eq!(narrow.frontier_pin, cap.frontier_pin);
                prop_assert_eq!(narrow.expires_at, req_expiry);
                // Whenever the parent is expired, any attenuated child is also expired.
                if cap.is_expired(now) {
                    prop_assert!(narrow.is_expired(now));
                }
            }
            Err(AttenuateError::LaterExpiry {
                cap_expires_at,
                requested,
            }) => {
                prop_assert!(req_expiry > expires_at);
                prop_assert_eq!(cap_expires_at, expires_at);
                prop_assert_eq!(requested, req_expiry);
            }
        }
    }

    #[test]
    fn query_path_cap_issue_from_cap_and_attenuate_invariants(
        g_id in any::<u8>(),
        expires_at in any::<u64>(),
        req_expiry in any::<u64>(),
        keep_mask in 0usize..8,
        include_foreign in any::<bool>(),
    ) {
        let snap = Snapshot::new(vec![assertion(g_id, 1, 10)]);
        let q_a = query_for(g_id, "a");
        let q_b = query_for(g_id, "b");
        let q_c = query_for(g_id, "c");
        let q_foreign = query_for(g_id.wrapping_add(1), "z");

        // Empty query slice is always rejected.
        prop_assert_eq!(
            QueryPathCap::issue_for_snapshot(graph(g_id), &[], &snap, expires_at),
            Err(PathIssueError::EmptyPathSet)
        );

        // from_cap lifts a single QueryCap into a singleton QueryPathCap.
        let single = QueryCap::issue_for_snapshot(graph(g_id), &q_a, &snap, expires_at);
        let lifted = QueryPathCap::from_cap(&single);
        prop_assert_eq!(lifted.graph, single.graph);
        prop_assert_eq!(lifted.frontier_pin, single.frontier_pin);
        prop_assert_eq!(lifted.expires_at, single.expires_at);
        prop_assert_eq!(lifted.query_digests.clone(), BTreeSet::from([single.query_digest]));
        prop_assert!(lifted.names(&q_a));
        prop_assert!(!lifted.names(&q_b));

        let path_cap = QueryPathCap::issue_for_snapshot(
            graph(g_id),
            &[q_a.clone(), q_b.clone(), q_c.clone()],
            &snap,
            expires_at,
        )
        .unwrap();

        let all = [q_a.digest(), q_b.digest(), q_c.digest()];
        let mut keep: Vec<[u8; 32]> = all
            .iter()
            .enumerate()
            .filter(|(i, _)| ((keep_mask >> i) & 1) == 1)
            .map(|(_, d)| *d)
            .collect();
        if include_foreign {
            keep.push(q_foreign.digest());
        }

        let res = path_cap.attenuate(&keep, req_expiry);
        if keep.is_empty() {
            prop_assert_eq!(res, Err(PathAttenuateError::EmptySubset));
        } else if include_foreign {
            prop_assert_eq!(
                res,
                Err(PathAttenuateError::NotInSet {
                    digest: q_foreign.digest()
                })
            );
        } else if req_expiry > expires_at {
            prop_assert_eq!(
                res,
                Err(PathAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: req_expiry,
                })
            );
        } else {
            let narrowed = res.unwrap();
            prop_assert_eq!(narrowed.graph, path_cap.graph);
            prop_assert_eq!(narrowed.frontier_pin, path_cap.frontier_pin);
            prop_assert_eq!(narrowed.expires_at, req_expiry);
            prop_assert!(narrowed.query_digests.is_subset(&path_cap.query_digests));
            prop_assert!(!narrowed.query_digests.is_empty());
        }
    }

    #[test]
    fn serve_and_serve_path_enforce_refusal_precedence_and_graph_isolation(
        g1 in 0u8..128,
        delta in 1u8..127,
        expires_at in 1u64..10_000,
        now in 0u64..20_000,
        wrong_query in any::<bool>(),
        mutate_g1 in any::<bool>(),
        mutate_g2 in any::<bool>(),
    ) {
        let g2 = g1.wrapping_add(delta);
        let snap_initial = Snapshot::new(vec![assertion(g1, 1, 10), assertion(g2, 2, 20)]);
        let q1 = query_for(g1, "s");
        let q_other = query_for(g1, "other");
        let cap = QueryCap::issue_for_snapshot(graph(g1), &q1, &snap_initial, expires_at);
        let path_cap = QueryPathCap::from_cap(&cap);

        let mut assertions = vec![assertion(g1, 1, 10), assertion(g2, 2, 20)];
        if mutate_g1 {
            assertions.push(assertion(g1, 3, 30));
        }
        if mutate_g2 {
            assertions.push(assertion(g2, 4, 40));
        }
        let snap_now = Snapshot::new(assertions);

        // Mutations in unrelated graph g2 never change g1's frontier.
        if !mutate_g1 {
            prop_assert_eq!(
                snap_now.graph_frontier(&graph(g1)),
                snap_initial.graph_frontier(&graph(g1))
            );
        }

        let presented = if wrong_query { &q_other } else { &q1 };
        let res_single = serve(&cap, presented, &snap_now, &Profile::INITIAL, now);
        let res_path = serve_path(&path_cap, presented, &snap_now, &Profile::INITIAL, now);

        if now >= expires_at {
            prop_assert_eq!(res_single, Err(ServeError::Expired));
            prop_assert_eq!(res_path, Err(ServeError::Expired));
        } else if wrong_query {
            prop_assert_eq!(res_single, Err(ServeError::DigestMismatch));
            prop_assert_eq!(res_path, Err(ServeError::DigestNotInSet));
        } else if mutate_g1 {
            prop_assert_eq!(res_single, Err(ServeError::FrontierMismatch));
            prop_assert_eq!(res_path, Err(ServeError::FrontierMismatch));
        } else {
            let page_single = res_single.unwrap();
            let page_path = res_path.unwrap();
            prop_assert_eq!(page_single.rows.len(), 1);
            prop_assert_eq!(page_path.rows, page_single.rows);
            prop_assert!(page_single.complete);
        }
    }

    #[test]
    fn classified_serve_never_widens_cap_authority(
        g1 in 0u8..128,
        delta in 1u8..127,
        g1_sens in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let g2 = g1.wrapping_add(delta);
        let snap = Snapshot::new(vec![assertion(g1, 1, 10), assertion(g2, 2, 20)]);
        let q1 = query_for(g1, "s");
        let cap = QueryCap::issue_for_snapshot(graph(g1), &q1, &snap, 1_000);
        let path_cap = QueryPathCap::from_cap(&cap);

        let classifications = HashMap::from([
            (graph(g1), g1_sens),
            (graph(g2), QuerySensitivity::S0),
        ]);
        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);

        let base_page = serve(&cap, &q1, &snap, &Profile::INITIAL, 500).unwrap();
        let cls_page = serve_classified(&cap, &q1, &snap, &Profile::INITIAL, 500, &ctx).unwrap();
        let cls_path_page =
            serve_path_classified(&path_cap, &q1, &snap, &Profile::INITIAL, 500, &ctx).unwrap();

        prop_assert_eq!(&cls_page.rows, &cls_path_page.rows);
        prop_assert!(cls_page.rows.len() <= base_page.rows.len());
    }
}

#[test]
fn error_classes_and_display_strings_are_non_empty_and_distinct() {
    let classes: BTreeSet<&str> = [
        ServeError::Expired.class(),
        ServeError::DigestMismatch.class(),
        ServeError::DigestNotInSet.class(),
        ServeError::FrontierMismatch.class(),
    ]
    .into_iter()
    .collect();
    assert_eq!(classes.len(), 4);
    assert!(classes.iter().all(|c| !c.is_empty()));

    assert!(!PathIssueError::EmptyPathSet.to_string().is_empty());
    assert!(!PathAttenuateError::EmptySubset.to_string().is_empty());
    assert!(
        !PathAttenuateError::NotInSet { digest: [0xab; 32] }
            .to_string()
            .is_empty()
    );
    assert!(
        !PathAttenuateError::LaterExpiry {
            cap_expires_at: 10,
            requested: 20,
        }
        .to_string()
        .is_empty()
    );
    assert!(
        !AttenuateError::LaterExpiry {
            cap_expires_at: 10,
            requested: 20,
        }
        .to_string()
        .is_empty()
    );
    assert!(!ServeError::Expired.to_string().is_empty());
    assert!(!ServeError::DigestMismatch.to_string().is_empty());
    assert!(!ServeError::DigestNotInSet.to_string().is_empty());
    assert!(!ServeError::FrontierMismatch.to_string().is_empty());
}
