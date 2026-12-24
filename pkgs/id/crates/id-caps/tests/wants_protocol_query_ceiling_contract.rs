//! Contract and property tests for `id_caps::query_ceiling` (`WANTS_PROTOCOL.md` drift audit).
//!
//! Pins the public contract of [`CeilingQueryCap`], [`CeilingAttenuateError`],
//! [`CeilingServeError`], and [`serve_within_ceiling`]:
//! - Issuance binds logical graph, query digest, freshness ceiling, and expiry.
//! - Expiry uses inclusive `now >= expires_at` semantics.
//! - Admission (`admits`) follows the partial order of `id_core::freshness::Frontier`.
//! - Attenuation narrows monotonically on both expiry and freshness ceiling, checking
//!   expiry before ceiling comparison.
//! - `serve_within_ceiling` enforces refusal precedence (`Expired` -> `DigestMismatch`
//!   -> `AboveCeiling`/`IncomparableFrontier` -> `Query`) and graph isolation.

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
use proptest::prelude::*;

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn term(tag: u8, byte: u8) -> Term {
    Term::typed(u64::from(tag), vec![byte])
}

fn assertion(graph_id: u8, record_id: u8) -> StoredAssertion {
    StoredAssertion {
        record: record(record_id),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(term(1, 10), term(2, 20), term(3, 30)),
        source_record: None,
    }
}

fn sample_query(graph_id: u8) -> Option<Query> {
    let s = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    })
}

fn multi_graph_snapshot() -> Snapshot {
    Snapshot::new(vec![assertion(7, 1), assertion(8, 2)])
}

fn list_frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

fn pair_frontier(alpha_seq: u64, beta_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([
        (InputId::new("alpha"), InputFrontier::list(alpha_seq, 0)),
        (InputId::new("beta"), InputFrontier::list(beta_seq, 0)),
    ])
}

fn foreign_frontier(rev: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("other"), InputFrontier::relation(rev))])
}

fn assert_std_error<E: std::error::Error>(err: &E) {
    assert!(!format!("{err}").is_empty());
}

#[test]
fn issue_pins_graph_query_digest_ceiling_and_expiry_boundaries() {
    let query_opt = sample_query(7);
    assert!(query_opt.is_some());
    let Some(query) = query_opt else {
        return;
    };

    let ceiling = list_frontier(42);
    let cap = CeilingQueryCap::issue(graph(7), &query, ceiling.clone(), 1_000);

    assert_eq!(cap.graph, graph(7));
    assert_eq!(cap.query_digest, query.digest());
    assert_eq!(cap.ceiling, ceiling);
    assert_eq!(cap.expires_at, 1_000);

    assert!(!cap.is_expired(0));
    assert!(!cap.is_expired(999));
    assert!(cap.is_expired(1_000));
    assert!(cap.is_expired(1_001));
    assert!(cap.is_expired(u64::MAX));

    let zero_exp = CeilingQueryCap::issue(graph(7), &query, ceiling, 0);
    assert!(zero_exp.is_expired(0));
}

#[test]
fn admits_follows_partial_order_for_single_and_multi_input_frontiers() {
    let query_opt = sample_query(7);
    assert!(query_opt.is_some());
    let Some(query) = query_opt else {
        return;
    };

    let cap = CeilingQueryCap::issue(graph(7), &query, pair_frontier(10, 20), 5_000);

    assert!(cap.admits(&pair_frontier(0, 0)));
    assert!(cap.admits(&pair_frontier(10, 19)));
    assert!(cap.admits(&pair_frontier(9, 20)));
    assert!(cap.admits(&pair_frontier(10, 20)));

    assert!(!cap.admits(&pair_frontier(11, 20)));
    assert!(!cap.admits(&pair_frontier(10, 21)));
    assert!(!cap.admits(&pair_frontier(11, 21)));

    // Incomparable on two-input partial order (alpha higher, beta lower).
    assert!(!cap.admits(&pair_frontier(12, 5)));
    // Incomparable due to disjoint input sets.
    assert!(!cap.admits(&foreign_frontier(1)));
    assert!(!cap.admits(&list_frontier(1)));
}

#[test]
fn attenuate_enforces_two_axis_narrowing_and_expiry_precedence() {
    let query_opt = sample_query(7);
    assert!(query_opt.is_some());
    let Some(query) = query_opt else {
        return;
    };

    let cap = CeilingQueryCap::issue(graph(7), &query, pair_frontier(10, 20), 1_000);

    // Self-attenuation (equal expiry and equal ceiling) succeeds and preserves identity.
    let same_res = cap.attenuate(1_000, pair_frontier(10, 20));
    assert!(same_res.is_ok());
    let Ok(same) = same_res else {
        return;
    };
    assert_eq!(same, cap);

    // Strict two-axis narrowing succeeds and chains transitively.
    let mid_res = cap.attenuate(800, pair_frontier(8, 15));
    assert!(mid_res.is_ok());
    let Ok(mid) = mid_res else {
        return;
    };
    assert_eq!(mid.graph, cap.graph);
    assert_eq!(mid.query_digest, cap.query_digest);
    assert_eq!(mid.expires_at, 800);
    assert!(mid.admits(&pair_frontier(8, 15)));
    assert!(!mid.admits(&pair_frontier(9, 15)));

    let leaf_res = mid.attenuate(500, pair_frontier(4, 10));
    assert!(leaf_res.is_ok());
    let Ok(leaf) = leaf_res else {
        return;
    };
    assert_eq!(leaf.expires_at, 500);
    assert!(leaf.admits(&pair_frontier(4, 10)));
    assert!(!leaf.admits(&pair_frontier(5, 10)));

    // Expiry check runs before ceiling comparison: later expiry + raised/incomparable ceiling
    // must still report LaterExpiry.
    assert_eq!(
        cap.attenuate(1_001, pair_frontier(99, 99)),
        Err(CeilingAttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        })
    );
    assert_eq!(
        cap.attenuate(1_001, foreign_frontier(1)),
        Err(CeilingAttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        })
    );

    // Raised ceiling refused.
    assert_eq!(
        cap.attenuate(900, pair_frontier(11, 20)),
        Err(CeilingAttenuateError::RaisedCeiling)
    );
    // Incomparable ceiling refused (both cross-axis and disjoint inputs).
    assert_eq!(
        cap.attenuate(900, pair_frontier(12, 10)),
        Err(CeilingAttenuateError::IncomparableCeiling)
    );
    assert_eq!(
        cap.attenuate(900, foreign_frontier(1)),
        Err(CeilingAttenuateError::IncomparableCeiling)
    );
}

#[test]
fn serve_within_ceiling_enforces_precedence_and_graph_isolation() {
    let q7_opt = sample_query(7);
    let q8_opt = sample_query(8);
    assert!(q7_opt.is_some());
    assert!(q8_opt.is_some());
    let (Some(q7), Some(q8)) = (q7_opt, q8_opt) else {
        return;
    };

    let snapshot = multi_graph_snapshot();
    let cap = CeilingQueryCap::issue(graph(7), &q7, list_frontier(10), 1_000);

    // 1. Expired takes precedence over DigestMismatch and AboveCeiling.
    let err_exp = serve_within_ceiling(
        &cap,
        &q8,
        &snapshot,
        &list_frontier(99),
        &Profile::INITIAL,
        1_000,
    );
    assert_eq!(err_exp, Err(CeilingServeError::Expired));
    assert_eq!(CeilingServeError::Expired.class(), "cap_expired");

    // 2. DigestMismatch takes precedence over AboveCeiling and IncomparableFrontier.
    let err_dig = serve_within_ceiling(
        &cap,
        &q8,
        &snapshot,
        &list_frontier(99),
        &Profile::INITIAL,
        500,
    );
    assert_eq!(err_dig, Err(CeilingServeError::DigestMismatch));
    assert_eq!(
        CeilingServeError::DigestMismatch.class(),
        "cap_digest_mismatch"
    );

    let err_dig_incomp = serve_within_ceiling(
        &cap,
        &q8,
        &snapshot,
        &foreign_frontier(1),
        &Profile::INITIAL,
        500,
    );
    assert_eq!(err_dig_incomp, Err(CeilingServeError::DigestMismatch));

    // 3. AboveCeiling refused before engine runs.
    let err_above = serve_within_ceiling(
        &cap,
        &q7,
        &snapshot,
        &list_frontier(11),
        &Profile::INITIAL,
        500,
    );
    assert_eq!(err_above, Err(CeilingServeError::AboveCeiling));
    assert_eq!(
        CeilingServeError::AboveCeiling.class(),
        "cap_above_freshness_ceiling"
    );

    // 4. IncomparableFrontier refused before engine runs.
    let err_incomp = serve_within_ceiling(
        &cap,
        &q7,
        &snapshot,
        &foreign_frontier(1),
        &Profile::INITIAL,
        500,
    );
    assert_eq!(err_incomp, Err(CeilingServeError::IncomparableFrontier));
    assert_eq!(
        CeilingServeError::IncomparableFrontier.class(),
        "cap_frontier_incomparable"
    );

    // 5. Valid cap whose query targets another graph is rejected by the engine read policy.
    let cross_graph_cap = CeilingQueryCap::issue(graph(7), &q8, list_frontier(10), 1_000);
    let err_unauth = serve_within_ceiling(
        &cross_graph_cap,
        &q8,
        &snapshot,
        &list_frontier(5),
        &Profile::INITIAL,
        500,
    );
    assert!(matches!(err_unauth, Err(CeilingServeError::Query(_))));
    if let Err(err) = err_unauth {
        assert!(!err.class().is_empty());
        assert_std_error(&err);
    }

    // 6. Admitted reads return only assertions from the cap's graph.
    let below_res = serve_within_ceiling(
        &cap,
        &q7,
        &snapshot,
        &list_frontier(7),
        &Profile::INITIAL,
        500,
    );
    assert!(below_res.is_ok());
    let Ok(below_page) = below_res else {
        return;
    };
    assert_eq!(below_page.rows.len(), 1);
    assert!(below_page.complete);

    let at_res = serve_within_ceiling(
        &cap,
        &q7,
        &snapshot,
        &list_frontier(10),
        &Profile::INITIAL,
        999,
    );
    assert!(at_res.is_ok());
    let Ok(at_page) = at_res else {
        return;
    };
    assert_eq!(at_page.rows.len(), 1);
    assert!(at_page.complete);
}

#[test]
fn error_display_and_std_error_contracts_hold() {
    let att_errors = [
        CeilingAttenuateError::LaterExpiry {
            cap_expires_at: 100,
            requested: 200,
        },
        CeilingAttenuateError::RaisedCeiling,
        CeilingAttenuateError::IncomparableCeiling,
    ];
    for err in att_errors {
        assert_std_error(&err);
    }
    let later_msg = format!(
        "{}",
        CeilingAttenuateError::LaterExpiry {
            cap_expires_at: 100,
            requested: 200,
        }
    );
    assert!(later_msg.contains("200"));
    assert!(later_msg.contains("100"));

    let serve_errors = [
        CeilingServeError::Expired,
        CeilingServeError::DigestMismatch,
        CeilingServeError::AboveCeiling,
        CeilingServeError::IncomparableFrontier,
    ];
    for err in serve_errors {
        assert_std_error(&err);
        assert!(!err.class().is_empty());
    }
}

proptest! {
    #[test]
    fn prop_expiry_boundary_matches_inclusive_comparison(
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let query_opt = sample_query(7);
        prop_assert!(query_opt.is_some());
        let Some(query) = query_opt else {
            return Ok(());
        };

        let cap = CeilingQueryCap::issue(graph(7), &query, list_frontier(10), expires_at);
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
    }

    #[test]
    fn prop_admits_matches_single_input_order(
        ceiling_seq in 0_u64..50_000,
        snap_seq in 0_u64..50_000,
    ) {
        let query_opt = sample_query(7);
        prop_assert!(query_opt.is_some());
        let Some(query) = query_opt else {
            return Ok(());
        };

        let cap = CeilingQueryCap::issue(graph(7), &query, list_frontier(ceiling_seq), 1_000);
        prop_assert_eq!(cap.admits(&list_frontier(snap_seq)), snap_seq <= ceiling_seq);
    }

    #[test]
    fn prop_attenuate_two_axis_monotone_and_never_widens(
        orig_exp in 1_u64..100_000,
        req_exp in 0_u64..120_000,
        orig_seq in 0_u64..10_000,
        req_seq in 0_u64..12_000,
        probe_seq in 0_u64..12_000,
    ) {
        let query_opt = sample_query(7);
        prop_assert!(query_opt.is_some());
        let Some(query) = query_opt else {
            return Ok(());
        };

        let parent = CeilingQueryCap::issue(graph(7), &query, list_frontier(orig_seq), orig_exp);
        let res = parent.attenuate(req_exp, list_frontier(req_seq));

        if req_exp > orig_exp {
            prop_assert_eq!(
                res,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: orig_exp,
                    requested: req_exp,
                })
            );
        } else if req_seq > orig_seq {
            prop_assert_eq!(res, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(child) = res {
                prop_assert_eq!(child.graph, parent.graph);
                prop_assert_eq!(child.query_digest, parent.query_digest);
                prop_assert_eq!(child.expires_at, req_exp);
                let probe = list_frontier(probe_seq);
                if child.admits(&probe) {
                    prop_assert!(parent.admits(&probe));
                }
            }
        }
    }

    #[test]
    fn prop_incomparable_two_input_frontiers_always_refused(
        a in 0_u64..5_000,
        b in 0_u64..5_000,
        da in 1_u64..1_000,
        db in 1_u64..1_000,
    ) {
        let query_opt = sample_query(7);
        prop_assert!(query_opt.is_some());
        let Some(query) = query_opt else {
            return Ok(());
        };

        let ceiling = pair_frontier(a, b + db);
        let incomparable = pair_frontier(a + da, b);
        let cap = CeilingQueryCap::issue(graph(7), &query, ceiling, 1_000);

        prop_assert!(!cap.admits(&incomparable));
        prop_assert_eq!(
            cap.attenuate(900, incomparable.clone()),
            Err(CeilingAttenuateError::IncomparableCeiling)
        );
        let snapshot = multi_graph_snapshot();
        prop_assert_eq!(
            serve_within_ceiling(&cap, &query, &snapshot, &incomparable, &Profile::INITIAL, 500),
            Err(CeilingServeError::IncomparableFrontier)
        );
    }

    #[test]
    fn prop_expired_always_precedes_digest_and_ceiling_errors(
        expires_at in 0_u64..50_000,
        extra in 0_u64..50_000,
        ceiling_seq in 0_u64..5_000,
        bump in 1_u64..5_000,
    ) {
        let q7_opt = sample_query(7);
        let q8_opt = sample_query(8);
        prop_assert!(q7_opt.is_some());
        prop_assert!(q8_opt.is_some());
        let (Some(q7), Some(q8)) = (q7_opt, q8_opt) else {
            return Ok(());
        };

        let cap = CeilingQueryCap::issue(graph(7), &q7, list_frontier(ceiling_seq), expires_at);
        let snapshot = multi_graph_snapshot();
        let now = expires_at + extra;
        let res = serve_within_ceiling(
            &cap,
            &q8,
            &snapshot,
            &list_frontier(ceiling_seq + bump),
            &Profile::INITIAL,
            now,
        );
        prop_assert_eq!(res, Err(CeilingServeError::Expired));
    }
}
