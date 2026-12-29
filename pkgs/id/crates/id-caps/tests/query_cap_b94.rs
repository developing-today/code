#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_cap::{
    AttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve, serve_path,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn query_for(graph_id: u8) -> Query {
    let var = Variable::new("s").unwrap();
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

fn sample_snapshot() -> Snapshot {
    let record = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [1; 32]));
    let triple = Triple::new(
        Term::typed(1, vec![10]),
        Term::typed(2, vec![20]),
        Term::typed(3, vec![30]),
    );
    Snapshot::new(vec![StoredAssertion {
        record,
        index: 0,
        graph: graph(7),
        triple,
        source_record: None,
    }])
}

#[test]
fn serve_succeeds_for_matching_snapshot_and_refuses_expired_or_wrong_query() {
    let snap = sample_snapshot();
    let q7 = query_for(7);
    let q8 = query_for(8);
    let cap = QueryCap::issue_for_snapshot(graph(7), &q7, &snap, 1_000);

    let page = serve(&cap, &q7, &snap, &Profile::INITIAL, 500).unwrap();
    assert_eq!(page.rows.len(), 1);

    assert_eq!(
        serve(&cap, &q7, &snap, &Profile::INITIAL, 1_000),
        Err(ServeError::Expired)
    );
    assert_eq!(
        serve(&cap, &q8, &snap, &Profile::INITIAL, 500),
        Err(ServeError::DigestMismatch)
    );
}

#[test]
fn attenuate_narrows_expiry_and_refuses_later_expiry() {
    let snap = sample_snapshot();
    let q7 = query_for(7);
    let cap = QueryCap::issue_for_snapshot(graph(7), &q7, &snap, 1_000);

    let narrowed = cap.attenuate(600).unwrap();
    assert_eq!(narrowed.expires_at, 600);
    assert!(narrowed.is_expired(600));
    assert!(matches!(
        narrowed.attenuate(601),
        Err(AttenuateError::LaterExpiry { .. })
    ));
}

#[test]
fn path_cap_rejects_empty_set_and_serves_member_query() {
    let snap = sample_snapshot();
    let q7 = query_for(7);
    let q8 = query_for(8);
    assert_eq!(
        QueryPathCap::issue_for_snapshot(graph(7), &[], &snap, 1_000),
        Err(PathIssueError::EmptyPathSet)
    );

    let path_cap = QueryPathCap::issue_for_snapshot(graph(7), &[q7.clone()], &snap, 1_000).unwrap();
    assert!(path_cap.names(&q7));
    assert!(!path_cap.names(&q8));
    assert!(serve_path(&path_cap, &q7, &snap, &Profile::INITIAL, 500).is_ok());
    assert_eq!(
        serve_path(&path_cap, &q8, &snap, &Profile::INITIAL, 500),
        Err(ServeError::DigestNotInSet)
    );
}
