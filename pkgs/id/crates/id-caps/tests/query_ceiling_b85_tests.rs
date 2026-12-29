#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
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

fn frontier_at(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

#[test]
fn ceiling_cap_admits_at_or_below_ceiling_and_rejects_above() {
    let cap = CeilingQueryCap::issue(
        LogicalGraphId::new([5; 32]),
        &sample_query(5),
        frontier_at(10),
        1_000,
    );
    assert!(cap.admits(&frontier_at(7)));
    assert!(cap.admits(&frontier_at(10)));
    assert!(!cap.admits(&frontier_at(11)));
}

#[test]
fn ceiling_attenuation_rejects_raising_ceiling_or_extending_expiry() {
    let cap = CeilingQueryCap::issue(
        LogicalGraphId::new([5; 32]),
        &sample_query(5),
        frontier_at(10),
        1_000,
    );
    assert_eq!(
        cap.attenuate(1_000, frontier_at(11)),
        Err(CeilingAttenuateError::RaisedCeiling)
    );
    assert_eq!(
        cap.attenuate(1_001, frontier_at(10)),
        Err(CeilingAttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        })
    );
    let narrowed = cap.attenuate(800, frontier_at(8)).expect("valid narrowing");
    assert!(narrowed.admits(&frontier_at(8)));
    assert!(!narrowed.admits(&frontier_at(9)));
}

#[test]
fn serve_within_ceiling_refuses_snapshot_above_ceiling() {
    let q = sample_query(5);
    let snapshot = Snapshot::new(Vec::new());
    let cap = CeilingQueryCap::issue(LogicalGraphId::new([5; 32]), &q, frontier_at(10), 1_000);
    let err = serve_within_ceiling(
        &cap,
        &q,
        &snapshot,
        &frontier_at(12),
        &Profile::INITIAL,
        500,
    )
    .unwrap_err();
    assert_eq!(err, CeilingServeError::AboveCeiling);
    assert!(!err.class().is_empty());
}
