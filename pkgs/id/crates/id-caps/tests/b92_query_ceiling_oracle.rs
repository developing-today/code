#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_ceiling::{
    serve_within_ceiling, CeilingAttenuateError, CeilingQueryCap, CeilingServeError,
};
use id_core::freshness::{FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::graph::LogicalGraphId;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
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
    let assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [1u8; 32])),
        index: 0,
        graph: graph(7),
        triple: Triple::new(
            Term::typed(1, vec![1]),
            Term::typed(2, vec![2]),
            Term::typed(3, vec![3]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![assertion])
}

#[test]
fn ceiling_admits_at_or_below_frontier_and_refuses_above() {
    let snap = snapshot();
    let q = query_for(7);
    let cap = CeilingQueryCap::issue(graph(7), &q, frontier(10), 1_000);
    assert!(cap.admits(&frontier(8)));
    assert!(cap.admits(&frontier(10)));
    assert!(!cap.admits(&frontier(11)));

    let page = serve_within_ceiling(&cap, &q, &snap, &frontier(10), &Profile::INITIAL, 500).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(
        serve_within_ceiling(&cap, &q, &snap, &frontier(11), &Profile::INITIAL, 500).unwrap_err(),
        CeilingServeError::AboveCeiling
    );
}

#[test]
fn ceiling_attenuation_refuses_raised_ceiling_and_later_expiry() {
    let q = query_for(7);
    let cap = CeilingQueryCap::issue(graph(7), &q, frontier(10), 1_000);
    let tighter = cap.attenuate(900, frontier(8)).unwrap();
    assert_eq!(tighter.expires_at, 900);
    assert_eq!(
        cap.attenuate(900, frontier(12)).unwrap_err(),
        CeilingAttenuateError::RaisedCeiling
    );
    assert_eq!(
        cap.attenuate(1_100, frontier(8)).unwrap_err(),
        CeilingAttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_100,
        }
    );
}

#[test]
fn expired_ceiling_cap_refuses_with_expired_class() {
    let snap = snapshot();
    let q = query_for(7);
    let cap = CeilingQueryCap::issue(graph(7), &q, frontier(10), 1_000);
    let err = serve_within_ceiling(&cap, &q, &snap, &frontier(5), &Profile::INITIAL, 1_000).unwrap_err();
    assert_eq!(err, CeilingServeError::Expired);
    assert_eq!(err.class(), "cap_expired");
}
