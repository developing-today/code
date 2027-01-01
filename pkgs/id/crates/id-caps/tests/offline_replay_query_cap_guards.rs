//! Defensive offline-replay verification guards for `id_caps::query_cap`.
//!
//! Covers monotonic expiry attenuation (`LaterExpiry`), boundary expiry
//! enforcement (`ServeError::Expired` at `now == expires_at`), query-digest
//! binding (`ServeError::DigestMismatch`), and per-graph frontier pin
//! enforcement (`ServeError::FrontierMismatch`) with unrelated-graph isolation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_cap::{AttenuateError, QueryCap, ServeError, serve};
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

fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn assertion(graph_id: u8, record_id: u8) -> StoredAssertion {
    StoredAssertion {
        record: record(record_id),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![record_id]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    }
}

fn query_for(graph_id: u8, var_name: &str) -> Query {
    let v = Variable::new(var_name).expect("valid variable name");
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(v.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![v],
        limit: None,
        cursor: None,
    }
}

#[test]
fn attenuation_refuses_later_expiry_and_expiry_boundary_is_closed() {
    let snap = Snapshot::new(vec![assertion(7, 1)]);
    let q = query_for(7, "s");
    let cap = QueryCap::issue_for_snapshot(graph(7), &q, &snap, 1_000);

    let widened = cap.attenuate(1_001);
    assert_eq!(
        widened,
        Err(AttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        }),
        "attenuation must never extend a capability's expiry"
    );

    let narrowed = cap.attenuate(900).expect("earlier expiry must succeed");
    assert_eq!(narrowed.graph, cap.graph);
    assert_eq!(narrowed.query_digest, cap.query_digest);
    assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
    assert!(narrowed.is_expired(900));
    assert!(!narrowed.is_expired(899));

    assert!(serve(&narrowed, &q, &snap, &Profile::INITIAL, 899).is_ok());
    assert_eq!(
        serve(&narrowed, &q, &snap, &Profile::INITIAL, 900)
            .expect_err("cap must expire at exact expires_at"),
        ServeError::Expired
    );
}

#[test]
fn serve_enforces_query_digest_and_per_graph_frontier_pin() {
    let snap_v1 = Snapshot::new(vec![assertion(7, 1), assertion(8, 2)]);
    let q_primary = query_for(7, "s");
    let q_other = query_for(7, "other_var");
    let cap = QueryCap::issue_for_snapshot(graph(7), &q_primary, &snap_v1, 2_000);

    assert_eq!(
        serve(&cap, &q_other, &snap_v1, &Profile::INITIAL, 1_500)
            .expect_err("replaying a cap with a different query must fail"),
        ServeError::DigestMismatch
    );

    // Mutating an unrelated logical graph (graph 8) must not invalidate graph 7's pin.
    let snap_unrelated_change =
        Snapshot::new(vec![assertion(7, 1), assertion(8, 2), assertion(8, 3)]);
    assert!(
        serve(
            &cap,
            &q_primary,
            &snap_unrelated_change,
            &Profile::INITIAL,
            1_500
        )
        .is_ok(),
        "unrelated logical graph mutation must not invalidate per-graph frontier pin"
    );

    // Mutating the pinned logical graph (graph 7) must fail closed with FrontierMismatch.
    let snap_pinned_change = Snapshot::new(vec![assertion(7, 1), assertion(7, 9), assertion(8, 2)]);
    assert_eq!(
        serve(
            &cap,
            &q_primary,
            &snap_pinned_change,
            &Profile::INITIAL,
            1_500
        )
        .expect_err("mutating the pinned logical graph must fail closed"),
        ServeError::FrontierMismatch
    );
}

// ---- fix-forward r11 content-compare union (published/offline-replay-query-cap-guards-v3) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn attenuation_refuses_later_expiry_and_expiry_boundary_is_closed_cc11() {
    let snap = Snapshot::new(vec![assertion(7, 1)]);
    let q = query_for(7, "s");
    let cap = QueryCap::issue_for_snapshot(graph(7), &q, &snap, 1_000);

    let widened = cap.attenuate(1_001);
    assert_eq!(
        widened,
        Err(AttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        }),
        "attenuation must never extend a capability's expiry"
    );

    let narrowed = cap.attenuate(900).expect("earlier expiry must succeed");
    assert_eq!(narrowed.graph, cap.graph);
    assert_eq!(narrowed.query_digest, cap.query_digest);
    assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
    assert!(narrowed.is_expired(900));
    assert!(!narrowed.is_expired(899));

    assert!(serve(&narrowed, &q, &snap, &Profile::INITIAL, 899).is_ok());
    assert_eq!(
        serve(&narrowed, &q, &snap, &Profile::INITIAL, 900)
            .expect_err("cap must expire at exact expires_at"),
        ServeError::Expired
    );
}

#[test]
fn serve_enforces_query_digest_and_per_graph_frontier_pin_cc11() {
    let snap_v1 = Snapshot::new(vec![assertion(7, 1), assertion(8, 2)]);
    let q_primary = query_for(7, "s");
    let q_other = query_for(7, "other_var");
    let cap = QueryCap::issue_for_snapshot(graph(7), &q_primary, &snap_v1, 2_000);

    assert_eq!(
        serve(&cap, &q_other, &snap_v1, &Profile::INITIAL, 1_500)
            .expect_err("replaying a cap with a different query must fail"),
        ServeError::DigestMismatch
    );

    // Mutating an unrelated logical graph (graph 8) must not invalidate graph 7's pin.
    let snap_unrelated_change =
        Snapshot::new(vec![assertion(7, 1), assertion(8, 2), assertion(8, 3)]);
    assert!(
        serve(
            &cap,
            &q_primary,
            &snap_unrelated_change,
            &Profile::INITIAL,
            1_500
        )
        .is_ok(),
        "unrelated logical graph mutation must not invalidate per-graph frontier pin"
    );

    // Mutating the pinned logical graph (graph 7) must fail closed with FrontierMismatch.
    let snap_pinned_change = Snapshot::new(vec![assertion(7, 1), assertion(7, 9), assertion(8, 2)]);
    assert_eq!(
        serve(
            &cap,
            &q_primary,
            &snap_pinned_change,
            &Profile::INITIAL,
            1_500
        )
        .expect_err("mutating the pinned logical graph must fail closed"),
        ServeError::FrontierMismatch
    );
}
