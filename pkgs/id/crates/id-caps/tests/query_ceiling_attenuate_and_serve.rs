#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

fn sample_query(graph_id: u8) -> Query {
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

fn sample_snapshot() -> Snapshot {
    let record =
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [1_u8; 32]));
    let assertion = StoredAssertion {
        record,
        index: 0,
        graph: graph(7),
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
fn ceiling_cap_attenuation_and_serve_enforcement() {
    let query = sample_query(7);
    let snapshot = sample_snapshot();
    let cap = CeilingQueryCap::issue(graph(7), &query, frontier(10), 1_000);

    assert!(!cap.is_expired(999));
    assert!(cap.is_expired(1_000));
    assert!(cap.admits(&frontier(7)));
    assert!(!cap.admits(&frontier(11)));

    let narrower = cap.attenuate(800, frontier(8)).unwrap();
    assert_eq!(narrower.expires_at, 800);
    assert!(matches!(
        cap.attenuate(1_200, frontier(8)),
        Err(CeilingAttenuateError::LaterExpiry { .. })
    ));
    assert_eq!(
        cap.attenuate(900, frontier(12)),
        Err(CeilingAttenuateError::RaisedCeiling)
    );

    let page = serve_within_ceiling(
        &cap,
        &query,
        &snapshot,
        &frontier(8),
        &Profile::INITIAL,
        500,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert!(page.complete);

    let above = serve_within_ceiling(
        &cap,
        &query,
        &snapshot,
        &frontier(15),
        &Profile::INITIAL,
        500,
    )
    .unwrap_err();
    assert_eq!(above.class(), CeilingServeError::AboveCeiling.class());

    let expired = serve_within_ceiling(
        &cap,
        &query,
        &snapshot,
        &frontier(8),
        &Profile::INITIAL,
        1_000,
    )
    .unwrap_err();
    assert_eq!(expired.class(), CeilingServeError::Expired.class());
}
