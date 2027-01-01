//! Pass-2 property-based tests for [`id_caps::query_cap`] (#18873, #18926, #22865).
//!
//! Covers `QueryCap` attenuation and expiry boundary semantics, `QueryCap::id`
//! field sensitivity, `QueryPathCap` issuance/membership/attenuation invariants,
//! `from_cap` embedding, and refusal ordering in `serve` / `serve_path`.

use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
    serve_path,
};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{Profile, Query, Snapshot, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn make_graph(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

fn make_query(graph_byte: u8, var_name: &str) -> Query {
    let var = Variable::new(var_name).ok();
    let projection = match var {
        Some(v) => vec![v],
        None => Vec::new(),
    };
    let subject = projection.first().cloned().map(TermPattern::Var);
    Query {
        patterns: vec![TriplePattern {
            graph: Some(make_graph(graph_byte)),
            subject,
            predicate: None,
            object: None,
        }],
        projection,
        limit: None,
        cursor: None,
    }
}

fn arb_var_name() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("s"),
        Just("t"),
        Just("u"),
        Just("v"),
        Just("w"),
        Just("x"),
    ]
}

proptest! {
    #[test]
    fn query_cap_expiry_and_attenuation_enforce_monotonic_narrowing(
        graph_byte in any::<u8>(),
        frontier_bytes in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        candidate_expiry in any::<u64>(),
        now in any::<u64>(),
        var_name in arb_var_name(),
    ) {
        let query = make_query(graph_byte, var_name);
        let cap = QueryCap::issue(
            make_graph(graph_byte),
            &query,
            Frontier(frontier_bytes),
            expires_at,
        );

        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.query_digest, query.digest());
        prop_assert_eq!(cap.frontier_pin, Frontier(frontier_bytes));

        match cap.attenuate(candidate_expiry) {
            Ok(narrowed) => {
                prop_assert!(candidate_expiry <= expires_at);
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
                prop_assert_eq!(narrowed.expires_at, candidate_expiry);
                if candidate_expiry < expires_at {
                    prop_assert_ne!(narrowed.id(), cap.id());
                } else {
                    prop_assert_eq!(narrowed.id(), cap.id());
                }
            }
            Err(err) => {
                prop_assert!(candidate_expiry > expires_at);
                prop_assert_eq!(
                    err,
                    AttenuateError::LaterExpiry {
                        cap_expires_at: expires_at,
                        requested: candidate_expiry,
                    }
                );
            }
        }
    }

    #[test]
    fn query_cap_id_changes_when_any_field_differs(
        g1 in any::<u8>(),
        g2 in any::<u8>(),
        f1 in any::<[u8; 32]>(),
        f2 in any::<[u8; 32]>(),
        e1 in any::<u64>(),
        e2 in any::<u64>(),
        v1 in arb_var_name(),
        v2 in arb_var_name(),
    ) {
        let q1 = make_query(g1, v1);
        let q2 = make_query(g2, v2);
        let c1 = QueryCap::issue(make_graph(g1), &q1, Frontier(f1), e1);
        let c2 = QueryCap::issue(make_graph(g2), &q2, Frontier(f2), e2);

        if c1 == c2 {
            prop_assert_eq!(c1.id(), c2.id());
        } else {
            prop_assert_ne!(c1.id(), c2.id());
        }
    }

    #[test]
    fn query_path_cap_rejects_empty_and_preserves_from_cap_equivalence(
        graph_byte in any::<u8>(),
        frontier_bytes in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        var_name in arb_var_name(),
    ) {
        let empty = QueryPathCap::issue(
            make_graph(graph_byte),
            &[],
            Frontier(frontier_bytes),
            expires_at,
        );
        prop_assert_eq!(empty, Err(PathIssueError::EmptyPathSet));

        let query = make_query(graph_byte, var_name);
        let cap = QueryCap::issue(
            make_graph(graph_byte),
            &query,
            Frontier(frontier_bytes),
            expires_at,
        );
        let path_cap = QueryPathCap::from_cap(&cap);
        prop_assert_eq!(path_cap.graph, cap.graph);
        prop_assert_eq!(path_cap.frontier_pin, cap.frontier_pin);
        prop_assert_eq!(path_cap.expires_at, cap.expires_at);
        prop_assert_eq!(path_cap.is_expired(now), cap.is_expired(now));
        prop_assert_eq!(path_cap.query_digests.len(), 1);
        prop_assert!(path_cap.names(&query));
    }

    #[test]
    fn query_path_cap_attenuation_refuses_empty_foreign_and_later_expiry(
        graph_byte in any::<u8>(),
        frontier_bytes in any::<[u8; 32]>(),
        expires_at in 1u64..=10_000,
        new_expiry in 0u64..=10_500,
    ) {
        let q1 = make_query(graph_byte, "s");
        let q2 = make_query(graph_byte, "t");
        let foreign = make_query(graph_byte, "z");
        let queries = [q1.clone(), q2.clone()];

        let issued = QueryPathCap::issue(
            make_graph(graph_byte),
            &queries,
            Frontier(frontier_bytes),
            expires_at,
        );
        match issued {
            Ok(path_cap) => {
                prop_assert_eq!(
                    path_cap.attenuate(&[], expires_at),
                    Err(PathAttenuateError::EmptySubset)
                );
                prop_assert_eq!(
                    path_cap.attenuate(&[foreign.digest()], expires_at),
                    Err(PathAttenuateError::NotInSet {
                        digest: foreign.digest(),
                    })
                );
                match path_cap.attenuate(&[q1.digest()], new_expiry) {
                    Ok(narrowed) => {
                        prop_assert!(new_expiry <= expires_at);
                        prop_assert_eq!(narrowed.query_digests.len(), 1);
                        prop_assert!(narrowed.names(&q1));
                        prop_assert!(!narrowed.names(&q2));
                        prop_assert_eq!(narrowed.expires_at, new_expiry);
                    }
                    Err(err) => {
                        prop_assert!(new_expiry > expires_at);
                        prop_assert_eq!(
                            err,
                            PathAttenuateError::LaterExpiry {
                                cap_expires_at: expires_at,
                                requested: new_expiry,
                            }
                        );
                    }
                }
            }
            Err(err) => {
                prop_assert!(false, "expected non-empty QueryPathCap::issue to succeed: {err}");
            }
        }
    }

    #[test]
    fn serve_and_serve_path_enforce_expiry_then_digest_then_frontier_order(
        graph_byte in any::<u8>(),
        expires_at in 1u64..=10_000,
    ) {
        let snapshot = Snapshot::new(Vec::new());
        let good_query = make_query(graph_byte, "s");
        let wrong_query = make_query(graph_byte, "t");
        let bad_frontier = Frontier([0xAA; 32]);
        let good_frontier = snapshot.graph_frontier(&make_graph(graph_byte));

        let expired_cap = QueryCap::issue(make_graph(graph_byte), &good_query, bad_frontier, expires_at);
        let expired_path = QueryPathCap::from_cap(&expired_cap);
        prop_assert_eq!(
            serve(&expired_cap, &wrong_query, &snapshot, &Profile::INITIAL, expires_at),
            Err(ServeError::Expired)
        );
        prop_assert_eq!(
            serve_path(&expired_path, &wrong_query, &snapshot, &Profile::INITIAL, expires_at),
            Err(ServeError::Expired)
        );

        let before = expires_at.saturating_sub(1);
        prop_assert_eq!(
            serve(&expired_cap, &wrong_query, &snapshot, &Profile::INITIAL, before),
            Err(ServeError::DigestMismatch)
        );
        prop_assert_eq!(
            serve_path(&expired_path, &wrong_query, &snapshot, &Profile::INITIAL, before),
            Err(ServeError::DigestNotInSet)
        );

        if bad_frontier != good_frontier {
            prop_assert_eq!(
                serve(&expired_cap, &good_query, &snapshot, &Profile::INITIAL, before),
                Err(ServeError::FrontierMismatch)
            );
            prop_assert_eq!(
                serve_path(&expired_path, &good_query, &snapshot, &Profile::INITIAL, before),
                Err(ServeError::FrontierMismatch)
            );
        }
    }
}
