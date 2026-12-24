#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;

fn sample_query(graph_id: u8) -> Query {
    let var = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_id; 32])),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

fn frontier(name: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(name), InputFrontier::list(head_seq, 0))])
}

#[test]
fn ceiling_cap_admits_at_and_below_ceiling_and_refuses_above() {
    let graph = LogicalGraphId::new([3u8; 32]);
    let query = sample_query(3);
    let cap = CeilingQueryCap::issue(graph, &query, frontier("feed", 10), 2_000);

    assert!(cap.admits(&frontier("feed", 5)));
    assert!(cap.admits(&frontier("feed", 10)));
    assert!(!cap.admits(&frontier("feed", 11)));
    assert!(!cap.admits(&frontier("other", 1)));
    assert!(!cap.is_expired(1_999));
    assert!(cap.is_expired(2_000));
}

#[test]
fn ceiling_cap_attenuate_allows_lower_ceiling_and_earlier_expiry() {
    let graph = LogicalGraphId::new([3u8; 32]);
    let query = sample_query(3);
    let cap = CeilingQueryCap::issue(graph, &query, frontier("feed", 10), 2_000);

    let narrowed = cap.attenuate(1_500, frontier("feed", 7)).unwrap();
    assert_eq!(narrowed.expires_at, 1_500);
    assert!(narrowed.admits(&frontier("feed", 7)));
    assert!(!narrowed.admits(&frontier("feed", 8)));
}

#[test]
fn ceiling_cap_attenuate_rejects_later_expiry_raised_or_incomparable_ceiling() {
    let graph = LogicalGraphId::new([3u8; 32]);
    let query = sample_query(3);
    let cap = CeilingQueryCap::issue(graph, &query, frontier("feed", 10), 2_000);

    assert!(matches!(
        cap.attenuate(2_001, frontier("feed", 10)),
        Err(CeilingAttenuateError::LaterExpiry { .. })
    ));
    assert!(matches!(
        cap.attenuate(1_500, frontier("feed", 11)),
        Err(CeilingAttenuateError::RaisedCeiling)
    ));
    assert!(matches!(
        cap.attenuate(1_500, frontier("other", 5)),
        Err(CeilingAttenuateError::IncomparableCeiling)
    ));
}
