#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn frontier_at(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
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
    let record = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [2; 32]));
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
fn serves_at_or_below_ceiling_and_refuses_above_ceiling() {
    let snap = sample_snapshot();
    let q = query_for(7);
    let cap = CeilingQueryCap::issue(graph(7), &q, frontier_at(10), 1_000);
    assert!(cap.admits(&frontier_at(10)));
    assert!(cap.admits(&frontier_at(5)));
    assert!(!cap.admits(&frontier_at(11)));

    assert!(
        serve_within_ceiling(&cap, &q, &snap, &frontier_at(8), &Profile::INITIAL, 500).is_ok()
    );
    assert_eq!(
        serve_within_ceiling(&cap, &q, &snap, &frontier_at(11), &Profile::INITIAL, 500),
        Err(CeilingServeError::AboveCeiling)
    );
}

#[test]
fn refuses_expired_and_digest_mismatch_before_running_engine() {
    let snap = sample_snapshot();
    let q7 = query_for(7);
    let q8 = query_for(8);
    let cap = CeilingQueryCap::issue(graph(7), &q7, frontier_at(10), 1_000);

    assert_eq!(
        serve_within_ceiling(&cap, &q7, &snap, &frontier_at(5), &Profile::INITIAL, 1_000),
        Err(CeilingServeError::Expired)
    );
    assert_eq!(
        serve_within_ceiling(&cap, &q8, &snap, &frontier_at(5), &Profile::INITIAL, 500),
        Err(CeilingServeError::DigestMismatch)
    );
}

#[test]
fn attenuate_narrows_both_axes_and_rejects_widening() {
    let q = query_for(7);
    let cap = CeilingQueryCap::issue(graph(7), &q, frontier_at(10), 1_000);
    let narrow = cap.attenuate(800, frontier_at(6)).unwrap();
    assert_eq!(narrow.expires_at, 800);
    assert!(narrow.admits(&frontier_at(6)));
    assert!(!narrow.admits(&frontier_at(7)));

    assert!(matches!(
        narrow.attenuate(900, frontier_at(6)),
        Err(CeilingAttenuateError::LaterExpiry { .. })
    ));
    assert_eq!(
        narrow.attenuate(800, frontier_at(7)),
        Err(CeilingAttenuateError::RaisedCeiling)
    );
}
