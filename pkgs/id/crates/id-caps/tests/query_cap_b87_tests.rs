#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_cap::{AttenuateError, QueryCap, QueryPathCap};
use id_core::graph::query::StoredAssertion;
use id_core::graph::query::{Query, Snapshot, TermPattern, TriplePattern, Variable};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn sample_graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn sample_query(graph_id: u8) -> Query {
    let var = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(sample_graph(graph_id)),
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
    let record = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [1u8; 32]));
    let assertion = StoredAssertion {
        record,
        index: 0,
        graph: sample_graph(5),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![assertion])
}

#[test]
fn query_cap_issue_pins_graph_digest_and_expiry() {
    let snapshot = sample_snapshot();
    let query = sample_query(5);
    let cap = QueryCap::issue_for_snapshot(sample_graph(5), &query, &snapshot, 1_000);

    assert_eq!(cap.graph, sample_graph(5));
    assert_eq!(cap.query_digest, query.digest());
    assert!(!cap.is_expired(999));
    assert!(cap.is_expired(1_000));
}

#[test]
fn query_cap_attenuate_narrows_expiry_and_rejects_widening() {
    let snapshot = sample_snapshot();
    let query = sample_query(5);
    let cap = QueryCap::issue_for_snapshot(sample_graph(5), &query, &snapshot, 1_000);

    let narrower = cap.attenuate(600).unwrap();
    assert_eq!(narrower.expires_at, 600);
    assert_eq!(narrower.query_digest, cap.query_digest);
    assert_eq!(narrower.frontier_pin, cap.frontier_pin);

    let err = cap.attenuate(1_001).unwrap_err();
    assert_eq!(
        err,
        AttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        }
    );
}

#[test]
fn query_path_cap_from_cap_names_only_original_query() {
    let snapshot = sample_snapshot();
    let q5 = sample_query(5);
    let q6 = sample_query(6);
    let cap = QueryCap::issue_for_snapshot(sample_graph(5), &q5, &snapshot, 1_000);
    let path_cap = QueryPathCap::from_cap(&cap);

    assert!(path_cap.names(&q5));
    assert!(!path_cap.names(&q6));
    assert!(!path_cap.is_expired(500));
    assert!(path_cap.is_expired(1_000));
}
