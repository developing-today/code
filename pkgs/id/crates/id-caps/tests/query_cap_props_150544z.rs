//! Property-based tests for `id_caps::query_cap` single-query and path
//! capability expiry boundaries, non-widening attenuation, digest binding,
//! and fail-closed `serve` / `serve_path` admission.

use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
    serve_path,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn query_for(graph_id: u8) -> Option<Query> {
    let var = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn snapshot_for(graph_id: u8, payload_byte: u8) -> Snapshot {
    let record = EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [payload_byte; 32],
    ));
    let triple = Triple::new(
        Term::typed(1, vec![payload_byte]),
        Term::typed(2, vec![20]),
        Term::typed(3, vec![30]),
    );
    Snapshot::new(vec![StoredAssertion {
        record,
        index: 0,
        graph: graph(graph_id),
        triple,
        source_record: None,
    }])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_query_cap_expiry_and_attenuation_never_widen(
        graph_id in 1u8..=200u8,
        expires_at in 1u64..=100_000u64,
        candidate_expiry in 0u64..=120_000u64,
        now in 0u64..=120_000u64,
    ) {
        let Some(q) = query_for(graph_id) else {
            prop_assert!(false, "valid variable name failed");
            return Ok(());
        };
        let snap = snapshot_for(graph_id, graph_id);
        let cap = QueryCap::issue_for_snapshot(graph(graph_id), &q, &snap, expires_at);

        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        match cap.attenuate(candidate_expiry) {
            Ok(narrowed) => {
                prop_assert!(candidate_expiry <= expires_at);
                prop_assert_eq!(narrowed.expires_at, candidate_expiry);
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
            }
            Err(AttenuateError::WidenedExpiry { requested, current }) => {
                prop_assert!(candidate_expiry > expires_at);
                prop_assert_eq!(requested, candidate_expiry);
                prop_assert_eq!(current, expires_at);
            }
        }
    }

    #[test]
    fn prop_serve_enforces_exact_expiry_and_query_digest(
        graph_id in 1u8..=100u8,
        other_id in 101u8..=200u8,
        expires_at in 1u64..=50_000u64,
        now in 0u64..=60_000u64,
    ) {
        let Some(q_good) = query_for(graph_id) else {
            prop_assert!(false, "valid variable name failed");
            return Ok(());
        };
        let Some(q_other) = query_for(other_id) else {
            prop_assert!(false, "valid variable name failed");
            return Ok(());
        };
        let snap = snapshot_for(graph_id, 42);
        let cap = QueryCap::issue_for_snapshot(graph(graph_id), &q_good, &snap, expires_at);

        let res = serve(&cap, &q_good, &snap, &Profile::INITIAL, now);
        if now >= expires_at {
            prop_assert_eq!(res, Err(ServeError::Expired));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(page) = res {
                prop_assert_eq!(page.rows.len(), 1);
            }
        }

        if now < expires_at {
            prop_assert_eq!(
                serve(&cap, &q_other, &snap, &Profile::INITIAL, now),
                Err(ServeError::DigestMismatch)
            );
        }
    }

    #[test]
    fn prop_query_path_cap_rejects_empty_and_attenuates_monotonically(
        g1 in 1u8..=80u8,
        g2 in 81u8..=160u8,
        expires_at in 10u64..=50_000u64,
        narrow_exp in 1u64..=50_000u64,
    ) {
        let Some(q1) = query_for(g1) else {
            prop_assert!(false, "valid variable name failed");
            return Ok(());
        };
        let Some(q2) = query_for(g2) else {
            prop_assert!(false, "valid variable name failed");
            return Ok(());
        };
        let snap = snapshot_for(g1, 9);

        let empty_res = QueryPathCap::issue_for_snapshot(graph(g1), &[], &snap, expires_at);
        prop_assert_eq!(empty_res, Err(PathIssueError::EmptyPath));

        let path_res = QueryPathCap::issue_for_snapshot(graph(g1), &[q1.clone(), q2.clone()], &snap, expires_at);
        prop_assert!(path_res.is_ok());
        if let Ok(path_cap) = path_res {
            prop_assert!(path_cap.names(&q1));
            prop_assert!(path_cap.names(&q2));
            prop_assert!(serve_path(&path_cap, &q1, &snap, &Profile::INITIAL, 0).is_ok());

            let kept = std::collections::BTreeSet::from([q1.digest()]);
            let att = path_cap.attenuate(&kept, narrow_exp);
            if narrow_exp <= expires_at {
                prop_assert!(att.is_ok());
                if let Ok(narrowed) = att {
                    prop_assert!(narrowed.names(&q1));
                    prop_assert!(!narrowed.names(&q2));
                    prop_assert_eq!(narrowed.expires_at, narrow_exp);
                }
            } else {
                prop_assert!(matches!(att, Err(PathAttenuateError::WidenedExpiry { .. })), "expected PathAttenuateError");
            }
        }
    }
}
