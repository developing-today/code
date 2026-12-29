#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_cap::{
    AttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_core::signed_envelope::LogicalGraphId;

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn query_for(graph_id: u8) -> Query {
    let s = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    }
}

fn snapshot() -> Snapshot {
    let make = |g: u8, r: u8| StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [r; 32])),
        index: 0,
        graph: graph(g),
        triple: Triple::new(
            Term::typed(1, vec![g]),
            Term::typed(2, vec![r]),
            Term::typed(3, vec![9]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![make(1, 1), make(2, 2)])
}

#[test]
fn query_cap_serves_pinned_graph_and_refuses_expired_or_other_query() {
    let snap = snapshot();
    let q1 = query_for(1);
    let cap = QueryCap::issue_for_snapshot(graph(1), &q1, &snap, 1_000);
    let page = serve(&cap, &q1, &snap, &Profile::INITIAL, 500).unwrap();
    assert_eq!(page.rows.len(), 1);

    assert_eq!(
        serve(&cap, &q1, &snap, &Profile::INITIAL, 1_000).unwrap_err(),
        ServeError::Expired
    );
    assert_eq!(
        serve(&cap, &query_for(2), &snap, &Profile::INITIAL, 500).unwrap_err(),
        ServeError::DigestMismatch
    );
}

#[test]
fn query_cap_attenuation_only_allows_earlier_expiry() {
    let snap = snapshot();
    let cap = QueryCap::issue_for_snapshot(graph(1), &query_for(1), &snap, 1_000);
    let narrower = cap.attenuate(800).unwrap();
    assert_eq!(narrower.expires_at, 800);
    assert_eq!(
        cap.attenuate(1_200).unwrap_err(),
        AttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_200,
        }
    );
}

#[test]
fn query_path_cap_rejects_empty_query_set() {
    let snap = snapshot();
    let err = QueryPathCap::issue_for_snapshot(graph(1), &[], &snap, 1_000).unwrap_err();
    assert_eq!(err, PathIssueError::EmptyPathSet);
}
