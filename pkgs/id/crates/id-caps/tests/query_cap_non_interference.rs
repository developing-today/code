//! Paired-world non-interference (NI-1) security suite for `id-caps::query_cap`
//! and `id-caps::query_ceiling` (#18437 / `IDEA-0571`).
//!
//! Verifies that `QueryCap::serve`, `QueryPathCap::serve_path` (including
//! `issue_for_snapshot`, `from_cap`, and `attenuate`), and
//! `CeilingQueryCap::serve_within_ceiling` produce byte-for-byte identical
//! pages, `Cost.scanned`, `QueryPage.snapshot` frontiers, opaque `Cursor` bytes,
//! cross-world cursor resumes (`S_1 <-> S_2`), and error variants/messages
//! regardless of arbitrary assertions in unauthorized graphs, and that
//! cross-graph cursor replay (BUG-QC-2) fails closed as `CursorExpired`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::query_cap::{QueryCap, QueryPathCap, ServeError, serve, serve_path};
use id_caps::query_ceiling::{CeilingQueryCap, CeilingServeError, serve_within_ceiling};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::cursor::{Cursor, Frontier};
use id_core::graph::query::{
    Profile, Query, QueryError, QueryPage, Snapshot, StoredAssertion, TermPattern, TriplePattern,
    Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

// ---------------------------------------------------------------------
// Shared constructors.

const fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn term(tag: u64, byte: u8) -> Term {
    Term::typed(tag, vec![byte])
}

fn text_term(s: &str) -> Term {
    Term::typed(1, s.as_bytes().to_vec())
}

fn var(name: &str) -> Variable {
    Variable::new(name).unwrap()
}

fn assertion(
    graph_id: u8,
    record_id: u8,
    index: u32,
    subject: Term,
    predicate: Term,
    object: Term,
) -> StoredAssertion {
    StoredAssertion {
        record: record(record_id),
        index,
        graph: graph(graph_id),
        triple: Triple::new(subject, predicate, object),
        source_record: None,
    }
}

fn freshness(seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("graph-7"), InputFrontier::list(seq, 0))])
}

// ---------------------------------------------------------------------
// Reusable Paired-World NI-1 Oracles for QueryCap / QueryPathCap / CeilingQueryCap.

fn assert_cap_serve_ni1<E, F>(
    base_query: &Query,
    s1: &Snapshot,
    s2: &Snapshot,
    authorized_graph: LogicalGraphId,
    serve_fn: F,
) -> Result<Vec<QueryPage>, String>
where
    E: PartialEq + std::fmt::Debug + std::fmt::Display,
    F: Fn(&Query, &Snapshot) -> Result<QueryPage, E>,
{
    let expected_frontier = s1.graph_frontier(&authorized_graph);
    if expected_frontier != s2.graph_frontier(&authorized_graph) {
        return Err(String::from(
            "authorized graph_frontier diverged between S1 and S2",
        ));
    }

    let mut pages = Vec::new();
    let mut c1 = base_query.cursor.clone();
    let mut c2 = base_query.cursor.clone();

    for page_idx in 0..128 {
        let mut q1 = base_query.clone();
        q1.cursor.clone_from(&c1);
        let mut q2 = base_query.clone();
        q2.cursor.clone_from(&c2);

        let r1 = serve_fn(&q1, s1);
        let r2 = serve_fn(&q2, s2);

        match (r1, r2) {
            (Err(e1), Err(e2)) => {
                if e1 != e2 {
                    return Err(format!("page {page_idx}: error diverged: {e1:?} != {e2:?}"));
                }
                if e1.to_string() != e2.to_string() {
                    return Err(format!(
                        "page {page_idx}: error display diverged: '{e1}' != '{e2}'"
                    ));
                }
                return Ok(pages);
            }
            (Ok(p1), Err(e2)) => {
                return Err(format!(
                    "page {page_idx}: S1 succeeded ({} rows) while S2 failed ({e2:?})",
                    p1.rows.len()
                ));
            }
            (Err(e1), Ok(p2)) => {
                return Err(format!(
                    "page {page_idx}: S1 failed ({e1:?}) while S2 succeeded ({} rows)",
                    p2.rows.len()
                ));
            }
            (Ok(p1), Ok(p2)) => {
                if p1.rows != p2.rows {
                    return Err(format!("page {page_idx}: rows diverged"));
                }
                if p1.complete != p2.complete {
                    return Err(format!("page {page_idx}: complete diverged"));
                }
                if p1.cost != p2.cost {
                    return Err(format!(
                        "page {page_idx}: cost diverged: {:?} != {:?}",
                        p1.cost, p2.cost
                    ));
                }
                if p1.snapshot != p2.snapshot || p1.snapshot != expected_frontier {
                    return Err(format!(
                        "page {page_idx}: snapshot frontier diverged: {:?} vs {:?}",
                        p1.snapshot, p2.snapshot
                    ));
                }
                let b1 = p1.next_cursor.as_ref().map(Cursor::as_bytes);
                let b2 = p2.next_cursor.as_ref().map(Cursor::as_bytes);
                if b1 != b2 {
                    return Err(format!("page {page_idx}: cursor bytes diverged"));
                }

                // Cross-world cursor replay S1 -> S2 and S2 -> S1.
                if c1.is_some() {
                    let cross_12 = serve_fn(&q1, s2);
                    let cross_21 = serve_fn(&q2, s1);
                    if cross_12.as_ref() != Ok(&p1) {
                        return Err(format!(
                            "page {page_idx}: cross-world replay S1->S2 diverged: {cross_12:?}"
                        ));
                    }
                    if cross_21.as_ref() != Ok(&p2) {
                        return Err(format!(
                            "page {page_idx}: cross-world replay S2->S1 diverged: {cross_21:?}"
                        ));
                    }
                }

                let next1 = p1.next_cursor.clone();
                let next2 = p2.next_cursor.clone();
                pages.push(p1);
                let Some(next_cursor) = next1 else {
                    return Ok(pages);
                };
                if let Some(prev_cursor) = c1.as_ref()
                    && next_cursor == *prev_cursor
                {
                    return Err(format!("page {page_idx}: cursor failed to advance"));
                }
                c1 = Some(next_cursor);
                c2 = next2;
            }
        }
    }

    Err(String::from("pagination exceeded 128 pages"))
}

// ---------------------------------------------------------------------
// 1. Deterministic Paired-World NI-1 Tests.

#[test]
fn serve_and_serve_path_frontier_pin_ignore_hidden_graphs() {
    // Regression witness for BUG-QC-1 across QueryCap, QueryPathCap, from_cap, attenuate.
    let visible = vec![
        assertion(7, 1, 0, text_term("n1"), text_term("rel"), text_term("n2")),
        assertion(7, 2, 0, text_term("n2"), text_term("rel"), text_term("n3")),
        assertion(7, 3, 0, text_term("n3"), text_term("rel"), text_term("n4")),
        assertion(7, 4, 0, text_term("n4"), text_term("rel"), text_term("n5")),
        assertion(7, 5, 0, text_term("n5"), text_term("rel"), text_term("n6")),
    ];
    let mut hidden_world = visible.clone();
    for i in 0_u8..45 {
        hidden_world.push(assertion(
            8 + (i % 5),
            100 + i,
            u32::from(i),
            text_term("n1"),
            text_term("rel"),
            text_term("secret"),
        ));
    }
    let mut mutated_hidden_world = visible.clone();
    mutated_hidden_world.push(assertion(
        12,
        250,
        9,
        text_term("other"),
        text_term("rel"),
        text_term("other_secret"),
    ));

    let s1 = Snapshot::new(visible);
    let s2 = Snapshot::new(hidden_world);
    let s3 = Snapshot::new(mutated_hidden_world);

    // Global frontiers all differ, proving hidden-graph mutations actually happened.
    assert_ne!(s1.frontier(), s2.frontier());
    assert_ne!(s2.frontier(), s3.frontier());
    assert_eq!(s1.graph_frontier(&graph(7)), s2.graph_frontier(&graph(7)));
    assert_eq!(s1.graph_frontier(&graph(7)), s3.graph_frontier(&graph(7)));

    for limit in [1_u32, 2, 3, 5] {
        for graph_opt in [Some(graph(7)), None] {
            let q = Query {
                patterns: vec![TriplePattern {
                    graph: graph_opt,
                    subject: Some(TermPattern::Var(var("s"))),
                    predicate: Some(TermPattern::Exact(text_term("rel"))),
                    object: Some(TermPattern::Var(var("o"))),
                }],
                projection: vec![var("s"), var("o")],
                limit: Some(limit),
                cursor: None,
            };
            let q_alt = Query {
                patterns: vec![TriplePattern {
                    graph: graph_opt,
                    subject: Some(TermPattern::Var(var("a"))),
                    predicate: None,
                    object: None,
                }],
                projection: vec![var("a")],
                limit: Some(limit),
                cursor: None,
            };

            let cap = QueryCap::issue_for_snapshot(graph(7), &q, &s1, 1_000);
            let cap_att = cap.attenuate(800).unwrap();
            let path_cap =
                QueryPathCap::issue_for_snapshot(graph(7), &[q.clone(), q_alt.clone()], &s1, 1_000)
                    .unwrap();
            let path_from = QueryPathCap::from_cap(&cap);
            let path_att = path_cap.attenuate(&[q.digest()], 800).unwrap();

            for (world_a, world_b) in [(&s1, &s2), (&s1, &s3), (&s2, &s3)] {
                let p_cap = assert_cap_serve_ni1(&q, world_a, world_b, graph(7), |query, snap| {
                    serve(&cap, query, snap, &Profile::INITIAL, 500)
                })
                .unwrap();
                let p_att = assert_cap_serve_ni1(&q, world_a, world_b, graph(7), |query, snap| {
                    serve(&cap_att, query, snap, &Profile::INITIAL, 500)
                })
                .unwrap();
                let p_path = assert_cap_serve_ni1(&q, world_a, world_b, graph(7), |query, snap| {
                    serve_path(&path_cap, query, snap, &Profile::INITIAL, 500)
                })
                .unwrap();
                let p_from = assert_cap_serve_ni1(&q, world_a, world_b, graph(7), |query, snap| {
                    serve_path(&path_from, query, snap, &Profile::INITIAL, 500)
                })
                .unwrap();
                let p_path_att =
                    assert_cap_serve_ni1(&q, world_a, world_b, graph(7), |query, snap| {
                        serve_path(&path_att, query, snap, &Profile::INITIAL, 500)
                    })
                    .unwrap();

                assert_eq!(p_cap, p_att);
                assert_eq!(p_cap, p_path);
                assert_eq!(p_cap, p_from);
                assert_eq!(p_cap, p_path_att);
                let total_rows: usize = p_cap.iter().map(|p| p.rows.len()).sum();
                assert_eq!(total_rows, 5);
            }
        }
    }
}

#[test]
fn serve_step_budget_exact_boundary_ignores_hidden_triples() {
    let hot_s = text_term("hot_s");
    let hot_p = text_term("hot_p");
    let hot_o = text_term("hot_o");

    let visible = vec![
        assertion(7, 1, 0, hot_s.clone(), hot_p.clone(), text_term("o1")),
        assertion(7, 2, 0, hot_s.clone(), hot_p.clone(), text_term("o2")),
        assertion(7, 3, 0, hot_s.clone(), hot_p.clone(), hot_o.clone()),
        assertion(7, 4, 0, text_term("x"), hot_p.clone(), hot_o.clone()),
    ];
    let mut hidden_1 = visible.clone();
    hidden_1.push(assertion(
        8,
        99,
        0,
        hot_s.clone(),
        hot_p.clone(),
        hot_o.clone(),
    ));
    let mut hidden_200 = visible.clone();
    for i in 0_u32..200 {
        hidden_200.push(assertion(
            8 + u8::try_from(i % 5).unwrap(),
            u8::try_from(50 + (i % 150)).unwrap(),
            i,
            hot_s.clone(),
            hot_p.clone(),
            hot_o.clone(),
        ));
    }

    let s0 = Snapshot::new(visible);
    let s1 = Snapshot::new(hidden_1);
    let s200 = Snapshot::new(hidden_200);

    let q = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(7)),
            subject: Some(TermPattern::Exact(hot_s)),
            predicate: Some(TermPattern::Exact(hot_p)),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("o")],
        limit: Some(2),
        cursor: None,
    };

    let cap = QueryCap::issue_for_snapshot(graph(7), &q, &s0, 1_000);
    let baseline = assert_cap_serve_ni1(&q, &s0, &s200, graph(7), |query, snap| {
        serve(&cap, query, snap, &Profile::INITIAL, 500)
    })
    .unwrap();
    let exact_cost = baseline.iter().map(|p| p.cost.scanned).max().unwrap();
    assert!(exact_cost > 0);

    for max_steps in 0..=(exact_cost + 1) {
        let prof = Profile {
            max_steps,
            ..Profile::INITIAL
        };
        assert_cap_serve_ni1(&q, &s0, &s1, graph(7), |query, snap| {
            serve(&cap, query, snap, &prof, 500)
        })
        .unwrap();
        assert_cap_serve_ni1(&q, &s0, &s200, graph(7), |query, snap| {
            serve(&cap, query, snap, &prof, 500)
        })
        .unwrap();
    }
}

#[test]
fn serve_multi_hop_no_hidden_bridging_and_no_hidden_fanout() {
    let node_a = text_term("A");
    let node_b = text_term("B");
    let node_c = text_term("C");
    let node_d = text_term("D");
    let hidden_mid = text_term("HIDDEN_MID");
    let rel = text_term("next");

    let visible = vec![
        assertion(7, 1, 0, node_a.clone(), rel.clone(), node_b.clone()),
        assertion(7, 2, 0, node_b.clone(), rel.clone(), node_c.clone()),
        assertion(7, 3, 0, node_c.clone(), rel.clone(), node_d.clone()),
    ];
    let mut with_hidden = visible.clone();
    // Hidden 2-hop shortcut A -> HIDDEN_MID -> D.
    with_hidden.push(assertion(
        8,
        10,
        0,
        node_a.clone(),
        rel.clone(),
        hidden_mid.clone(),
    ));
    with_hidden.push(assertion(8, 11, 0, hidden_mid, rel.clone(), node_d));
    // Hidden fan-out on visible join vertices.
    for i in 0_u32..80 {
        with_hidden.push(assertion(
            9 + u8::try_from(i % 4).unwrap(),
            u8::try_from(40 + (i % 100)).unwrap(),
            i,
            if i % 2 == 0 {
                node_a.clone()
            } else {
                node_b.clone()
            },
            rel.clone(),
            text_term(&format!("hid_{i}")),
        ));
    }

    let s1 = Snapshot::new(visible);
    let s2 = Snapshot::new(with_hidden);

    let two_hop = Query {
        patterns: vec![
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Exact(node_a)),
                predicate: Some(TermPattern::Exact(rel.clone())),
                object: Some(TermPattern::Var(var("x"))),
            },
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(var("x"))),
                predicate: Some(TermPattern::Exact(rel)),
                object: Some(TermPattern::Var(var("y"))),
            },
        ],
        projection: vec![var("x"), var("y")],
        limit: Some(1),
        cursor: None,
    };

    let cap = QueryCap::issue_for_snapshot(graph(7), &two_hop, &s1, 1_000);
    let pages = assert_cap_serve_ni1(&two_hop, &s1, &s2, graph(7), |query, snap| {
        serve(&cap, query, snap, &Profile::INITIAL, 500)
    })
    .unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].rows.len(), 1);
    assert_eq!(pages[0].rows[0].values, vec![node_b, node_c]);
}

#[test]
fn serve_error_indistinguishability() {
    let visible = vec![
        assertion(7, 1, 0, text_term("s1"), text_term("p"), text_term("o1")),
        assertion(7, 2, 0, text_term("s2"), text_term("p"), text_term("o2")),
    ];
    let mut with_hidden = visible.clone();
    with_hidden.push(assertion(
        8,
        9,
        0,
        text_term("h"),
        text_term("p"),
        text_term("o"),
    ));

    let s1 = Snapshot::new(visible);
    let s2 = Snapshot::new(with_hidden);

    let q7 = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(7)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(1),
        cursor: None,
    };
    let q8 = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(8)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(1),
        cursor: None,
    };

    let cap7 = QueryCap::issue_for_snapshot(graph(7), &q7, &s1, 1_000);
    let path7 =
        QueryPathCap::issue_for_snapshot(graph(7), std::slice::from_ref(&q7), &s1, 1_000).unwrap();
    let cap_for_q8_on_g7 = QueryCap::issue_for_snapshot(graph(7), &q8, &s1, 1_000);
    let mut bad_frontier = cap7;
    bad_frontier.frontier_pin = Frontier([0xee; 32]);

    let check_same_err = |e1: ServeError, e2: ServeError, expected: ServeError| {
        assert_eq!(e1, expected);
        assert_eq!(e1, e2);
        assert_eq!(e1.class(), e2.class());
        assert_eq!(e1.to_string(), e2.to_string());
    };

    // Expired.
    check_same_err(
        serve(&cap7, &q7, &s1, &Profile::INITIAL, 1_000).unwrap_err(),
        serve(&cap7, &q7, &s2, &Profile::INITIAL, 1_000).unwrap_err(),
        ServeError::Expired,
    );
    // DigestMismatch.
    check_same_err(
        serve(&cap7, &q8, &s1, &Profile::INITIAL, 500).unwrap_err(),
        serve(&cap7, &q8, &s2, &Profile::INITIAL, 500).unwrap_err(),
        ServeError::DigestMismatch,
    );
    // DigestNotInSet.
    check_same_err(
        serve_path(&path7, &q8, &s1, &Profile::INITIAL, 500).unwrap_err(),
        serve_path(&path7, &q8, &s2, &Profile::INITIAL, 500).unwrap_err(),
        ServeError::DigestNotInSet,
    );
    // FrontierMismatch.
    check_same_err(
        serve(&bad_frontier, &q7, &s1, &Profile::INITIAL, 500).unwrap_err(),
        serve(&bad_frontier, &q7, &s2, &Profile::INITIAL, 500).unwrap_err(),
        ServeError::FrontierMismatch,
    );
    // UnauthorizedGraph (same whether graph(8) is absent in s1 or populated in s2).
    check_same_err(
        serve(&cap_for_q8_on_g7, &q8, &s1, &Profile::INITIAL, 500).unwrap_err(),
        serve(&cap_for_q8_on_g7, &q8, &s2, &Profile::INITIAL, 500).unwrap_err(),
        ServeError::Query(QueryError::UnauthorizedGraph),
    );
    // CursorMismatch.
    let mut q_bad_cur = q7.clone();
    q_bad_cur.cursor = Some(Cursor::from_bytes(vec![0x01, 0x02]));
    check_same_err(
        serve(&cap7, &q_bad_cur, &s1, &Profile::INITIAL, 500).unwrap_err(),
        serve(&cap7, &q_bad_cur, &s2, &Profile::INITIAL, 500).unwrap_err(),
        ServeError::Query(QueryError::CursorMismatch),
    );
    // CursorExpired (stale frontier cursor).
    let mut q_exp_cur = q7.clone();
    q_exp_cur.cursor = Some(Cursor::new(Frontier([0x11; 32]), q7.digest(), 0, 1));
    check_same_err(
        serve(&cap7, &q_exp_cur, &s1, &Profile::INITIAL, 500).unwrap_err(),
        serve(&cap7, &q_exp_cur, &s2, &Profile::INITIAL, 500).unwrap_err(),
        ServeError::Query(QueryError::CursorExpired),
    );
}

#[test]
fn cross_graph_cursor_confusion_is_refused() {
    // Regression witness for BUG-QC-2: unnamed-graph query cursor minted under cap_7
    // MUST fail closed as CursorExpired when replayed under cap_8 (even when both
    // graphs share identical assertion IDs across snapshots), while from_cap &
    // attenuate on the SAME graph stay 100% interoperable.
    let s_both = Snapshot::new(vec![
        assertion(7, 1, 0, term(1, 1), term(2, 1), term(3, 1)),
        assertion(7, 2, 0, term(1, 2), term(2, 1), term(3, 2)),
        assertion(8, 1, 0, term(1, 1), term(2, 1), term(3, 1)),
        assertion(8, 2, 0, term(1, 2), term(2, 1), term(3, 2)),
    ]);

    let unnamed_q = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(1),
        cursor: None,
    };

    let cap_7 = QueryCap::issue_for_snapshot(graph(7), &unnamed_q, &s_both, 1_000);
    let cap_8 = QueryCap::issue_for_snapshot(graph(8), &unnamed_q, &s_both, 1_000);
    let cap_7_att = cap_7.attenuate(800).unwrap();
    let path_7 = QueryPathCap::from_cap(&cap_7);

    let p1 = serve(&cap_7, &unnamed_q, &s_both, &Profile::INITIAL, 500).unwrap();
    let cursor_7 = p1.next_cursor.unwrap();

    let mut resume_q = unnamed_q;
    resume_q.cursor = Some(cursor_7);

    // Cross-graph replay under cap_8 MUST fail closed with CursorExpired!
    assert_eq!(
        serve(&cap_8, &resume_q, &s_both, &Profile::INITIAL, 500),
        Err(ServeError::Query(QueryError::CursorExpired))
    );

    // Same-graph replay under attenuated cap_7 and QueryPathCap::from_cap(&cap_7) succeeds!
    let p2_orig = serve(&cap_7, &resume_q, &s_both, &Profile::INITIAL, 500).unwrap();
    let p2_att = serve(&cap_7_att, &resume_q, &s_both, &Profile::INITIAL, 500).unwrap();
    let p2_path = serve_path(&path_7, &resume_q, &s_both, &Profile::INITIAL, 500).unwrap();
    assert_eq!(p2_orig.rows.len(), 1);
    assert!(p2_orig.complete);
    assert_eq!(p2_orig, p2_att);
    assert_eq!(p2_orig, p2_path);

    // Even a cursor crafted with graph(8)'s exact matching frontier and default
    // generation 0 is rejected because CapReadPolicy binds `authority_generation`
    // to the graph id via domain-separated SHA-256.
    let mut forged_gen0 = resume_q;
    forged_gen0.cursor = Some(Cursor::new(
        s_both.graph_frontier(&graph(8)),
        forged_gen0.digest(),
        0,
        1,
    ));
    assert_eq!(
        serve(&cap_8, &forged_gen0, &s_both, &Profile::INITIAL, 500),
        Err(ServeError::Query(QueryError::CursorExpired))
    );
}

#[test]
fn ceiling_query_cap_paired_world_non_interference() {
    let visible = vec![
        assertion(7, 1, 0, text_term("a"), text_term("p"), text_term("1")),
        assertion(7, 2, 0, text_term("b"), text_term("p"), text_term("2")),
        assertion(7, 3, 0, text_term("c"), text_term("p"), text_term("3")),
    ];
    let mut with_hidden = visible.clone();
    for i in 0_u8..30 {
        with_hidden.push(assertion(
            8 + (i % 4),
            100 + i,
            0,
            text_term("a"),
            text_term("p"),
            text_term("secret"),
        ));
    }
    let s1 = Snapshot::new(visible);
    let s2 = Snapshot::new(with_hidden);
    assert_ne!(s1.frontier(), s2.frontier());

    let q = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(7)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Exact(text_term("p"))),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("s"), var("o")],
        limit: Some(1),
        cursor: None,
    };

    let ceiling = freshness(10);
    let snap_freshness = freshness(7);
    let cap = CeilingQueryCap::issue(graph(7), &q, ceiling, 1_000);

    let pages = assert_cap_serve_ni1(&q, &s1, &s2, graph(7), |query, snap| {
        serve_within_ceiling(&cap, query, snap, &snap_freshness, &Profile::INITIAL, 500)
    })
    .unwrap();
    assert_eq!(pages.len(), 3);

    // Above-ceiling error parity across both worlds.
    let too_fresh = freshness(11);
    let e1 = serve_within_ceiling(&cap, &q, &s1, &too_fresh, &Profile::INITIAL, 500).unwrap_err();
    let e2 = serve_within_ceiling(&cap, &q, &s2, &too_fresh, &Profile::INITIAL, 500).unwrap_err();
    assert_eq!(e1, CeilingServeError::AboveCeiling);
    assert_eq!(e1, e2);
    assert_eq!(e1.to_string(), e2.to_string());
}

#[test]
fn ceiling_query_cap_cursor_isolation_across_graphs_types_and_attenuation() {
    let s = Snapshot::new(vec![
        assertion(7, 1, 0, text_term("a"), text_term("p"), text_term("1")),
        assertion(7, 2, 0, text_term("b"), text_term("p"), text_term("2")),
        assertion(8, 1, 0, text_term("a"), text_term("p"), text_term("1")),
        assertion(8, 2, 0, text_term("b"), text_term("p"), text_term("2")),
    ]);
    let q = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Exact(text_term("p"))),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("s"), var("o")],
        limit: Some(1),
        cursor: None,
    };

    let ceiling = freshness(10);
    let snap_f = freshness(7);

    let cap7 = CeilingQueryCap::issue(graph(7), &q, ceiling.clone(), 1_000);
    let cap8 = CeilingQueryCap::issue(graph(8), &q, ceiling, 1_000);

    let page1 = serve_within_ceiling(&cap7, &q, &s, &snap_f, &Profile::INITIAL, 500).unwrap();
    let cursor7 = page1.next_cursor.expect("page 1 must return cursor");

    // 1. Cross-graph cursor replay (graph 7 cursor -> graph 8 CeilingQueryCap) fails closed!
    let mut q_with_c7 = q.clone();
    q_with_c7.cursor = Some(cursor7.clone());
    assert_eq!(
        serve_within_ceiling(&cap8, &q_with_c7, &s, &snap_f, &Profile::INITIAL, 500),
        Err(CeilingServeError::Query(QueryError::CursorExpired))
    );

    // 2. Forged generation-0 cursor fails closed!
    let forged_gen0 = Cursor::new(s.graph_frontier(&graph(7)), q.digest(), 0, 1);
    let mut q_gen0 = q.clone();
    q_gen0.cursor = Some(forged_gen0);
    assert_eq!(
        serve_within_ceiling(&cap7, &q_gen0, &s, &snap_f, &Profile::INITIAL, 500),
        Err(CeilingServeError::Query(QueryError::CursorExpired))
    );

    // 3. Cross-cap-type cursor replay (QueryCap(graph 7) <-> CeilingQueryCap(graph 7)) fails closed!
    let regular_cap7 = QueryCap::issue_for_snapshot(graph(7), &q, &s, 1_000);
    let regular_page1 = serve(&regular_cap7, &q, &s, &Profile::INITIAL, 500).unwrap();
    let regular_cursor = regular_page1.next_cursor.expect("regular page 1 cursor");
    assert_ne!(regular_cursor, cursor7);

    let mut q_from_regular = q.clone();
    q_from_regular.cursor = Some(regular_cursor);
    assert_eq!(
        serve_within_ceiling(&cap7, &q_from_regular, &s, &snap_f, &Profile::INITIAL, 500),
        Err(CeilingServeError::Query(QueryError::CursorExpired))
    );

    let mut q_from_ceiling = q.clone();
    q_from_ceiling.cursor = Some(cursor7.clone());
    assert_eq!(
        serve(&regular_cap7, &q_from_ceiling, &s, &Profile::INITIAL, 500),
        Err(ServeError::Query(QueryError::CursorExpired))
    );

    // 4. Attenuated CeilingQueryCap for the same graph resumes the cursor seamlessly!
    let attenuated = cap7.attenuate(900, freshness(8)).unwrap();
    let mut q_resume = q;
    q_resume.cursor = Some(cursor7);
    let page2 =
        serve_within_ceiling(&attenuated, &q_resume, &s, &snap_f, &Profile::INITIAL, 500).unwrap();
    assert_eq!(page2.rows.len(), 1);
    assert!(page2.complete);
    assert!(page2.next_cursor.is_none());
}

// ---------------------------------------------------------------------
// 2. Negative / Sanity Oracle Meta-Tests.

#[test]
fn negative_oracle_catches_real_leaks() {
    let a1 = assertion(7, 1, 0, text_term("a"), text_term("p"), text_term("1"));
    let a2 = assertion(7, 2, 0, text_term("b"), text_term("p"), text_term("2"));
    let hidden = assertion(8, 99, 0, text_term("h"), text_term("p"), text_term("h"));

    let s1 = Snapshot::new(vec![a1.clone()]);
    let s2_hidden = Snapshot::new(vec![a1.clone(), hidden]);
    let s2_extra_vis = Snapshot::new(vec![a1, a2]);

    // 1. Raw global frontier differs between s1 and s2_hidden (confirming the old
    //    pin check `snapshot.frontier() != cap.frontier_pin` would have leaked!).
    assert_ne!(s1.frontier(), s2_hidden.frontier());
    let q = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(7)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(5),
        cursor: None,
    };
    let legacy_bad_cap = QueryCap::issue(graph(7), &q, s2_hidden.frontier(), 1_000);
    // Mistakenly pinning the global frontier of a multi-graph snapshot fails closed!
    assert_eq!(
        serve(&legacy_bad_cap, &q, &s2_hidden, &Profile::INITIAL, 500),
        Err(ServeError::FrontierMismatch)
    );

    // 2. Real visible leak (s1 vs s2_extra_vis) is immediately rejected by our NI-1 oracle!
    let cap_s1 = QueryCap::issue_for_snapshot(graph(7), &q, &s1, 1_000);
    assert!(
        assert_cap_serve_ni1(&q, &s1, &s2_extra_vis, graph(7), |query, snap| {
            serve(&cap_s1, query, snap, &Profile::INITIAL, 500)
        })
        .is_err()
    );

    // 3. A stuck cursor that fails to advance is rejected immediately on page 1.
    let q_one = Query {
        limit: Some(1),
        ..q
    };
    let cap_two = QueryCap::issue_for_snapshot(graph(7), &q_one, &s2_extra_vis, 1_000);
    let first_page = serve(&cap_two, &q_one, &s2_extra_vis, &Profile::INITIAL, 500).unwrap();
    assert!(first_page.next_cursor.is_some());
    let stuck_err = assert_cap_serve_ni1(
        &q_one,
        &s2_extra_vis,
        &s2_extra_vis,
        graph(7),
        |_query, _snap| Ok::<QueryPage, ServeError>(first_page.clone()),
    )
    .unwrap_err();
    assert_eq!(stuck_err, "page 1: cursor failed to advance");
}

#[test]
fn worst_case_five_assertion_three_wildcard_pagination_terminates_with_ni1() {
    // Deterministic worst-case boundary for the proptest envelope:
    // 5 visible assertions x 3 unconstrained wildcard patterns at limit = 1
    // and max_steps = 10_000 yields exactly 5^3 = 125 (< 128) full pages with
    // cross-world cursor resume and strict cursor advancement on every page.
    let visible: Vec<StoredAssertion> = (0_u8..5)
        .map(|i| assertion(7, i + 1, 0, term(1, i), term(2, i % 3), term(3, i)))
        .collect();

    let mut a1 = visible.clone();
    for i in 0_u8..12 {
        a1.push(assertion(
            8 + (i % 5),
            50 + i,
            u32::from(i % 3),
            term(1, i % 4),
            term(2, i % 3),
            term(3, i % 4),
        ));
    }

    let mut a2 = Vec::new();
    for i in 0_u8..20 {
        a2.push(assertion(
            8 + (i % 5),
            80 + i,
            u32::from(i % 3),
            term(1, (i + 1) % 4),
            term(2, (i + 2) % 3),
            term(3, (i + 3) % 4),
        ));
    }
    a2.extend(visible);

    let s1 = Snapshot::new(a1);
    let s2 = Snapshot::new(a2);

    let q = Query {
        patterns: vec![
            TriplePattern {
                graph: Some(graph(7)),
                subject: None,
                predicate: None,
                object: None,
            },
            TriplePattern {
                graph: Some(graph(7)),
                subject: Some(TermPattern::Var(var("x"))),
                predicate: None,
                object: None,
            },
            TriplePattern {
                graph: Some(graph(7)),
                subject: None,
                predicate: Some(TermPattern::Var(var("y"))),
                object: None,
            },
        ],
        projection: vec![var("x"), var("y")],
        limit: Some(1),
        cursor: None,
    };
    let profile = Profile {
        page_default: 3,
        row_ceiling: 4,
        max_steps: 10_000,
    };

    let cap = QueryCap::issue_for_snapshot(graph(7), &q, &s1, 1_000);
    let path_cap = QueryPathCap::from_cap(&cap);

    let pages_serve = assert_cap_serve_ni1(&q, &s1, &s2, graph(7), |query, snap| {
        serve(&cap, query, snap, &profile, 500)
    })
    .expect("125-page worst-case serve must terminate cleanly with zero NI-1 leaks");
    assert_eq!(pages_serve.len(), 125);
    for (idx, page) in pages_serve.iter().enumerate() {
        assert_eq!(page.rows.len(), 1);
        if idx + 1 < 125 {
            assert!(!page.complete);
            assert!(page.next_cursor.is_some());
        } else {
            assert!(page.complete);
            assert!(page.next_cursor.is_none());
        }
    }

    let pages_path = assert_cap_serve_ni1(&q, &s1, &s2, graph(7), |query, snap| {
        serve_path(&path_cap, query, snap, &profile, 500)
    })
    .expect("125-page worst-case serve_path must terminate cleanly with zero NI-1 leaks");
    assert_eq!(pages_path, pages_serve);
}

// ---------------------------------------------------------------------
// 3. Randomized Proptest Paired-World Suite (256 cases).

#[derive(Debug, Clone)]
struct Spec {
    graph_id: u8,
    record_id: u8,
    index: u32,
    s: u8,
    p: u8,
    o: u8,
}

impl Spec {
    fn build(&self) -> StoredAssertion {
        assertion(
            self.graph_id,
            self.record_id,
            self.index,
            term(1, self.s),
            term(2, self.p),
            term(3, self.o),
        )
    }
}

fn spec_strategy(graph_range: std::ops::RangeInclusive<u8>) -> impl Strategy<Value = Spec> {
    (graph_range, 0_u8..12, 0_u32..3, 0_u8..4, 0_u8..3, 0_u8..4).prop_map(
        |(graph_id, record_id, index, s, p, o)| Spec {
            graph_id,
            record_id,
            index,
            s,
            p,
            o,
        },
    )
}

fn term_pat(tag: u64, max: u8) -> impl Strategy<Value = Option<TermPattern>> {
    prop_oneof![
        Just(None),
        (0_u8..max).prop_map(move |v| Some(TermPattern::Exact(term(tag, v)))),
        prop_oneof![Just("x"), Just("y")].prop_map(|n| Some(TermPattern::Var(var(n)))),
    ]
}

fn cap_pattern_strategy() -> impl Strategy<Value = TriplePattern> {
    (
        prop_oneof![Just(Some(graph(7))), Just(None), Just(Some(graph(8))),],
        term_pat(1, 4),
        term_pat(2, 3),
        term_pat(3, 4),
    )
        .prop_map(|(graph, subject, predicate, object)| TriplePattern {
            graph,
            subject,
            predicate,
            object,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn proptest_query_cap_paired_world_non_interference(
        // Bound visible assertions to <= 5 so even worst-case 3 unconstrained
        // wildcard patterns at limit = 1 and max_steps = 10_000 produce at most
        // 5^3 = 125 (< 128) pages and terminate deterministically across seeds.
        visible in prop::collection::vec(spec_strategy(7..=7), 0..=5),
        hidden1 in prop::collection::vec(spec_strategy(8..=12), 0..18),
        hidden2 in prop::collection::vec(spec_strategy(8..=12), 0..22),
        patterns in prop::collection::vec(cap_pattern_strategy(), 1..=3),
        limit in 1_u32..=4,
        max_steps in prop_oneof![0_u64..=6, 7_u64..=30, Just(10_000_u64)],
    ) {
        let mut a1: Vec<StoredAssertion> = visible.iter().map(Spec::build).collect();
        a1.extend(hidden1.iter().map(Spec::build));
        let mut a2: Vec<StoredAssertion> = hidden2.iter().map(Spec::build).collect();
        a2.extend(visible.iter().map(Spec::build));

        let s1 = Snapshot::new(a1);
        let s2 = Snapshot::new(a2);

        let mut projection = Vec::new();
        for name in ["x", "y"] {
            let v = var(name);
            if patterns.iter().any(|p| {
                [&p.subject, &p.predicate, &p.object]
                    .into_iter()
                    .any(|pos| matches!(pos, Some(TermPattern::Var(found)) if found == &v))
            }) {
                projection.push(v);
            }
        }

        let q = Query {
            patterns,
            projection,
            limit: Some(limit),
            cursor: None,
        };
        let profile = Profile {
            page_default: 3,
            row_ceiling: 4,
            max_steps,
        };

        let cap = QueryCap::issue_for_snapshot(graph(7), &q, &s1, 1_000);
        let path_cap = QueryPathCap::from_cap(&cap);

        let r_serve = assert_cap_serve_ni1(&q, &s1, &s2, graph(7), |query, snap| {
            serve(&cap, query, snap, &profile, 500)
        });
        prop_assert!(r_serve.is_ok(), "serve NI-1 violation: {:?}", r_serve.err());

        let r_path = assert_cap_serve_ni1(&q, &s1, &s2, graph(7), |query, snap| {
            serve_path(&path_cap, query, snap, &profile, 500)
        });
        prop_assert!(r_path.is_ok(), "serve_path NI-1 violation: {:?}", r_path.err());
    }
}
