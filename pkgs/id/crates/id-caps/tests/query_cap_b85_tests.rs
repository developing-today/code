#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{Profile, Query, Snapshot, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;

fn sample_query(graph_byte: u8) -> Query {
    let var = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

#[test]
fn query_cap_attenuation_enforces_monotonic_expiry() {
    let g = LogicalGraphId::new([1; 32]);
    let q = sample_query(1);
    let cap = QueryCap::issue(g, &q, Frontier([0u8; 32]), 1_000);
    assert!(!cap.is_expired(999));
    assert!(cap.is_expired(1_000));

    assert_eq!(
        cap.attenuate(1_001),
        Err(AttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        })
    );
    let shorter = cap.attenuate(500).expect("earlier expiry allowed");
    assert_eq!(shorter.expires_at, 500);
}

#[test]
fn query_path_cap_rejects_empty_sets_and_tracks_named_queries() {
    let g = LogicalGraphId::new([2; 32]);
    assert_eq!(
        QueryPathCap::issue(g, &[], Frontier([0u8; 32]), 500),
        Err(PathIssueError::EmptyPathSet)
    );

    let q1 = sample_query(2);
    let q2 = sample_query(3);
    let path_cap = QueryPathCap::issue(g, &[q1.clone()], Frontier([0u8; 32]), 500).unwrap();
    assert!(path_cap.names(&q1));
    assert!(!path_cap.names(&q2));
    assert_eq!(
        path_cap.attenuate(&[], 400),
        Err(PathAttenuateError::EmptySubset)
    );
}

#[test]
fn serve_refuses_expired_cap_with_stable_error_class() {
    let g = LogicalGraphId::new([4; 32]);
    let q = sample_query(4);
    let snapshot = Snapshot::new(Vec::new());
    let cap = QueryCap::issue_for_snapshot(g, &q, &snapshot, 100);
    let err = serve(&cap, &q, &snapshot, &Profile::INITIAL, 100).unwrap_err();
    assert_eq!(err, ServeError::Expired);
    assert!(!err.class().is_empty());
}
