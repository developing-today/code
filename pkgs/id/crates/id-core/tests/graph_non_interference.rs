//! Paired-world non-interference (NI-1) security suite for `id-core::graph`
//! (#18437 / `IDEA-0571`).
//!
//! For any two snapshots or navigation graphs `(G_1, G_2)` whose caller-visible
//! subgraphs are identical (`Vis(G_1, policy) == Vis(G_2, policy)`), every
//! observable output — rows, ordering, `complete`/truncation flags,
//! `Cost.scanned`, `QueryPage.snapshot`, opaque `Cursor`/`NavCursor` bytes,
//! cross-world cursor replay (`G_1 <-> G_2`), wire JSON/text, `GraphView`
//! rendering, and error variants/messages — must be byte-for-byte identical.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::cursor::{Cursor, Frontier};
use id_core::graph::navigation::{
    Bound, Bounds, Direction, Edge, EdgeKind, NavCursor, NavError, NavGraph, Node, NodeId,
    NodeKind, Page, PathResult, Request, Truncation, backlinks, history_for_object, neighbors,
    path, threads_for_object,
};
use id_core::graph::navigation_wire::{
    WireOp, WireRequest, WireResponse, execute as wire_execute, render_text, to_json,
};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot,
    StoredAssertion, TermPattern, TriplePattern, Variable, run,
};
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::graph::view::GraphView;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

// ---------------------------------------------------------------------
// Shared constructors and policies.

const TEXT_TAG: u64 = 1;

const fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

const fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn term(tag: u64, byte: u8) -> Term {
    Term::typed(tag, vec![byte])
}

fn text_term(s: &str) -> Term {
    Term::typed(TEXT_TAG, s.as_bytes().to_vec())
}

const fn obj_term(seed: u8) -> Term {
    Term::Object(ObjectRef::Content(ContentId::new(
        HashProfile::RawBlake3_256,
        [seed; 32],
    )))
}

fn var(name: &str) -> Variable {
    Variable::new(name).unwrap()
}

const fn assertion(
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

#[derive(Debug, Clone)]
struct Policy {
    readable: BTreeSet<[u8; 32]>,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl Policy {
    fn new(graphs: &[u8]) -> Self {
        Self {
            readable: graphs
                .iter()
                .copied()
                .map(|n| *graph(n).as_bytes())
                .collect(),
            generation: 0,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        }
    }

    const fn with_generation(mut self, generation: u64) -> Self {
        self.generation = generation;
        self
    }

    const fn low_disclosure(mut self) -> Self {
        self.disclosure = DisclosureProfile::LowDisclosure;
        self
    }
}

impl GraphReadPolicy for Policy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.readable.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

struct AllGraphs;

impl GraphReadPolicy for AllGraphs {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        true
    }
}

fn nid(s: &str) -> NodeId {
    NodeId::new(s)
}

fn make_node(id: &str, kind: NodeKind, created_at: u64) -> Node {
    Node {
        id: nid(id),
        kind,
        created_at,
        disputed: false,
    }
}

fn make_edge(kind: EdgeKind, from: &str, to: &str, created_at: u64) -> Edge {
    Edge {
        kind,
        from: nid(from),
        to: nid(to),
        created_at,
        part_anchor: None,
        disputed: false,
    }
}

// ---------------------------------------------------------------------
// Reusable Paired-World NI-1 Oracles (returning Result<(), String> so
// negative meta-tests directly verify leak detection on the real oracle).

fn assert_query_ni1(
    base_query: &Query,
    g1: &Snapshot,
    g2: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<Vec<QueryPage>, String> {
    let f1 = g1.visible_frontier(policy);
    let f2 = g2.visible_frontier(policy);
    if f1 != f2 {
        return Err(format!("visible_frontier diverged: {f1:?} != {f2:?}"));
    }

    let mut pages = Vec::new();
    let mut cursor_g1 = base_query.cursor.clone();
    let mut cursor_g2 = base_query.cursor.clone();

    for page_idx in 0..256 {
        let mut q1 = base_query.clone();
        q1.cursor.clone_from(&cursor_g1);
        let mut q2 = base_query.clone();
        q2.cursor.clone_from(&cursor_g2);

        let r1 = run(&q1, g1, policy, profile);
        let r2 = run(&q2, g2, policy, profile);

        match (r1, r2) {
            (Err(e1), Err(e2)) => {
                if e1 != e2 {
                    return Err(format!("page {page_idx}: error diverged: {e1:?} != {e2:?}"));
                }
                if e1.class() != e2.class() || e1.to_string() != e2.to_string() {
                    return Err(format!(
                        "page {page_idx}: error formatting diverged: '{e1}' != '{e2}'"
                    ));
                }
                return Ok(pages);
            }
            (Ok(p1), Err(e2)) => {
                return Err(format!(
                    "page {page_idx}: g1 succeeded ({} rows) while g2 failed ({e2:?})",
                    p1.rows.len()
                ));
            }
            (Err(e1), Ok(p2)) => {
                return Err(format!(
                    "page {page_idx}: g1 failed ({e1:?}) while g2 succeeded ({} rows)",
                    p2.rows.len()
                ));
            }
            (Ok(p1), Ok(p2)) => {
                if p1.rows != p2.rows {
                    return Err(format!("page {page_idx}: rows diverged"));
                }
                if p1.complete != p2.complete {
                    return Err(format!(
                        "page {page_idx}: complete diverged: {} != {}",
                        p1.complete, p2.complete
                    ));
                }
                if p1.cost != p2.cost {
                    return Err(format!(
                        "page {page_idx}: cost diverged: {:?} != {:?}",
                        p1.cost, p2.cost
                    ));
                }
                if p1.snapshot != p2.snapshot || p1.snapshot != f1 {
                    return Err(format!(
                        "page {page_idx}: snapshot frontier diverged: {:?} vs {:?} (visible {:?})",
                        p1.snapshot, p2.snapshot, f1
                    ));
                }
                let b1 = p1.next_cursor.as_ref().map(Cursor::as_bytes);
                let b2 = p2.next_cursor.as_ref().map(Cursor::as_bytes);
                if b1 != b2 {
                    return Err(format!(
                        "page {page_idx}: cursor bytes diverged: {b1:?} != {b2:?}"
                    ));
                }

                // Cross-world cursor replay on the current cursor when present.
                if cursor_g1.is_some() {
                    let cross_1_to_2 = run(&q1, g2, policy, profile);
                    let cross_2_to_1 = run(&q2, g1, policy, profile);
                    if cross_1_to_2.as_ref() != Ok(&p1) {
                        return Err(format!(
                            "page {page_idx}: cross-world replay G1->G2 diverged: {cross_1_to_2:?}"
                        ));
                    }
                    if cross_2_to_1.as_ref() != Ok(&p2) {
                        return Err(format!(
                            "page {page_idx}: cross-world replay G2->G1 diverged: {cross_2_to_1:?}"
                        ));
                    }
                }

                let next1 = p1.next_cursor.clone();
                let next2 = p2.next_cursor.clone();
                pages.push(p1);
                let Some(next_cursor) = next1 else {
                    return Ok(pages);
                };
                if let Some(prev_cursor) = cursor_g1.as_ref()
                    && next_cursor == *prev_cursor
                {
                    return Err(format!("page {page_idx}: cursor failed to advance"));
                }
                cursor_g1 = Some(next_cursor);
                cursor_g2 = next2;
            }
        }
    }

    Err(String::from("pagination exceeded 256 pages"))
}

fn assert_nav_page_ni1<T, F>(
    g1: &NavGraph,
    g2: &NavGraph,
    base_request: &Request,
    can_see: &dyn Fn(&NodeId) -> bool,
    bounds: &Bounds,
    op: F,
) -> Result<Vec<Page<T>>, String>
where
    T: PartialEq + std::fmt::Debug,
    F: Fn(&NavGraph, &Request, &dyn Fn(&NodeId) -> bool, &Bounds) -> Result<Page<T>, NavError>,
{
    let mut pages = Vec::new();
    let mut c1 = base_request.cursor.clone();
    let mut c2 = base_request.cursor.clone();

    for page_idx in 0..128 {
        let mut r1 = base_request.clone();
        r1.cursor.clone_from(&c1);
        let mut r2 = base_request.clone();
        r2.cursor.clone_from(&c2);

        let out1 = op(g1, &r1, can_see, bounds);
        let out2 = op(g2, &r2, can_see, bounds);

        match (out1, out2) {
            (Err(e1), Err(e2)) => {
                if e1 != e2 {
                    return Err(format!(
                        "nav page {page_idx}: error diverged: {e1:?} != {e2:?}"
                    ));
                }
                return Ok(pages);
            }
            (Ok(_), Err(e2)) => {
                return Err(format!(
                    "nav page {page_idx}: g1 succeeded while g2 failed ({e2:?})"
                ));
            }
            (Err(e1), Ok(_)) => {
                return Err(format!(
                    "nav page {page_idx}: g1 failed ({e1:?}) while g2 succeeded"
                ));
            }
            (Ok(p1), Ok(p2)) => {
                if p1.items != p2.items {
                    return Err(format!("nav page {page_idx}: items diverged"));
                }
                if p1.truncated != p2.truncated {
                    return Err(format!(
                        "nav page {page_idx}: truncation diverged: {:?} != {:?}",
                        p1.truncated, p2.truncated
                    ));
                }
                let b1 = p1.next.as_ref().map(NavCursor::as_bytes);
                let b2 = p2.next.as_ref().map(NavCursor::as_bytes);
                if b1 != b2 {
                    return Err(format!(
                        "nav page {page_idx}: NavCursor bytes diverged: {b1:?} != {b2:?}"
                    ));
                }

                if c1.is_some() {
                    let cross_12 = op(g2, &r1, can_see, bounds);
                    let cross_21 = op(g1, &r2, can_see, bounds);
                    if cross_12.as_ref() != Ok(&p1) {
                        return Err(format!(
                            "nav page {page_idx}: cross-world NavCursor replay G1->G2 diverged"
                        ));
                    }
                    if cross_21.as_ref() != Ok(&p2) {
                        return Err(format!(
                            "nav page {page_idx}: cross-world NavCursor replay G2->G1 diverged"
                        ));
                    }
                }

                let next1 = p1.next.clone();
                let next2 = p2.next.clone();
                pages.push(p1);
                if next1.is_none() {
                    return Ok(pages);
                }
                c1 = next1;
                c2 = next2;
            }
        }
    }

    Err(String::from("nav pagination exceeded 128 pages"))
}

fn assert_nav_path_ni1(
    g1: &NavGraph,
    g2: &NavGraph,
    request: &Request,
    to: &NodeId,
    max_depth: usize,
    can_see: &dyn Fn(&NodeId) -> bool,
    bounds: &Bounds,
) -> Result<Result<PathResult, NavError>, String> {
    let r1 = path(g1, request, to, max_depth, can_see, bounds);
    let r2 = path(g2, request, to, max_depth, can_see, bounds);
    if r1 != r2 {
        return Err(format!("path diverged: {r1:?} != {r2:?}"));
    }
    Ok(r1)
}

fn assert_wire_ni1(
    g1: &NavGraph,
    g2: &NavGraph,
    base_request: &WireRequest,
    can_see: &dyn Fn(&NodeId) -> bool,
    bounds: &Bounds,
) -> Result<(), String> {
    let mut cursor = base_request.cursor.clone();
    for page_idx in 0..64 {
        let mut req = base_request.clone();
        req.cursor.clone_from(&cursor);
        let a1 = wire_execute(g1, &req, can_see, bounds);
        let a2 = wire_execute(g2, &req, can_see, bounds);
        if a1 != a2 {
            return Err(format!(
                "wire page {page_idx}: WireResponse diverged: {a1:?} != {a2:?}"
            ));
        }
        let j1 = to_json(&a1);
        let j2 = to_json(&a2);
        if j1 != j2 {
            return Err(format!("wire page {page_idx}: JSON diverged: {j1} != {j2}"));
        }
        let t1 = render_text(&a1);
        let t2 = render_text(&a2);
        if t1 != t2 {
            return Err(format!("wire page {page_idx}: text diverged: {t1} != {t2}"));
        }
        match a1 {
            WireResponse::Page {
                next: Some(next_cursor),
                ..
            } => {
                // Cross-world replay check with next cursor from g1 against g2 and vice versa.
                let mut next_req = base_request.clone();
                next_req.cursor = Some(next_cursor.clone());
                let cross1 = wire_execute(g2, &next_req, can_see, bounds);
                let cross2 = wire_execute(g1, &next_req, can_see, bounds);
                if cross1 != cross2 {
                    return Err(format!(
                        "wire page {page_idx}: cross-world wire cursor replay diverged"
                    ));
                }
                cursor = Some(next_cursor);
            }
            _ => return Ok(()),
        }
    }
    Err(String::from("wire pagination exceeded 64 pages"))
}

// ---------------------------------------------------------------------
// 1. Deterministic Regression Witnesses.

#[test]
fn visible_frontier_and_graph_frontier_invariants() {
    let a1 = assertion(1, 10, 0, term(1, 1), term(2, 1), term(3, 1));
    let a2 = assertion(1, 10, 1, term(1, 2), term(2, 1), term(3, 2));
    let h1 = assertion(2, 10, 0, term(1, 1), term(2, 1), term(3, 1));
    let h2 = assertion(2, 10, 1, term(1, 2), term(2, 1), term(3, 2));

    let s_only_1 = Snapshot::new(vec![a1.clone(), a2.clone()]);
    let s_both = Snapshot::new(vec![h2.clone(), a2, h1.clone(), a1]);
    let s_only_2 = Snapshot::new(vec![h1, h2]);

    // visible_frontier(&AllGraphs) == frontier() byte-for-byte.
    assert_eq!(s_only_1.visible_frontier(&AllGraphs), s_only_1.frontier());
    assert_eq!(s_both.visible_frontier(&AllGraphs), s_both.frontier());

    // graph_frontier(&g) == visible_frontier(&Only(g)) byte-for-byte.
    let only_1 = Policy::new(&[1]);
    let only_2 = Policy::new(&[2]);
    let only_empty = Policy::new(&[9]);
    assert_eq!(
        s_both.graph_frontier(&graph(1)),
        s_both.visible_frontier(&only_1)
    );
    assert_eq!(
        s_both.graph_frontier(&graph(2)),
        s_both.visible_frontier(&only_2)
    );
    assert_eq!(
        s_both.graph_frontier(&graph(9)),
        s_both.visible_frontier(&only_empty)
    );

    // Paired-world invariance: hidden graph(2) never perturbs visible_frontier(&only_1).
    assert_eq!(
        s_only_1.visible_frontier(&only_1),
        s_both.visible_frontier(&only_1)
    );
    assert_eq!(s_only_1.frontier(), s_both.visible_frontier(&only_1));

    // Distinct non-empty graphs with identical assertion IDs MUST have distinct frontiers.
    assert_ne!(
        s_only_1.graph_frontier(&graph(1)),
        s_only_2.graph_frontier(&graph(2))
    );
    assert_ne!(
        s_both.graph_frontier(&graph(1)),
        s_both.graph_frontier(&graph(2))
    );
}

#[test]
fn query_frontier_and_cursor_ignore_hidden_graphs() {
    // Regression witness for LEAK Q-1.
    let visible = vec![
        assertion(
            1,
            1,
            0,
            text_term("alice"),
            text_term("knows"),
            text_term("bob"),
        ),
        assertion(
            1,
            2,
            0,
            text_term("bob"),
            text_term("knows"),
            text_term("carol"),
        ),
        assertion(
            1,
            3,
            0,
            text_term("carol"),
            text_term("knows"),
            text_term("dave"),
        ),
        assertion(
            1,
            4,
            0,
            text_term("dave"),
            text_term("knows"),
            text_term("erin"),
        ),
        assertion(
            1,
            5,
            0,
            text_term("erin"),
            text_term("knows"),
            text_term("frank"),
        ),
    ];
    let mut with_hidden = visible.clone();
    for i in 0_u8..40 {
        with_hidden.push(assertion(
            2 + (i % 3),
            100 + i,
            u32::from(i),
            text_term("alice"),
            text_term("knows"),
            text_term("secret"),
        ));
    }

    let g1 = Snapshot::new(visible);
    let g2 = Snapshot::new(with_hidden);
    let policy = Policy::new(&[1]).with_generation(7);

    // Global frontiers MUST differ (proving hidden data is actually present in g2).
    assert_ne!(g1.frontier(), g2.frontier());

    for limit in [1_u32, 2, 3, 5] {
        for graph_opt in [None, Some(graph(1))] {
            let q = Query {
                patterns: vec![TriplePattern {
                    graph: graph_opt,
                    subject: Some(TermPattern::Var(var("s"))),
                    predicate: Some(TermPattern::Exact(text_term("knows"))),
                    object: Some(TermPattern::Var(var("o"))),
                }],
                projection: vec![var("s"), var("o")],
                limit: Some(limit),
                cursor: None,
            };
            let pages = assert_query_ni1(&q, &g1, &g2, &policy, &Profile::INITIAL).unwrap();
            let total_rows: usize = pages.iter().map(|p| p.rows.len()).sum();
            assert_eq!(total_rows, 5);
        }
    }

    // Empty readable graph vs densely populated hidden graphs.
    let empty_policy = Policy::new(&[9]);
    let empty_q = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(2),
        cursor: None,
    };
    let empty_pages =
        assert_query_ni1(&empty_q, &g1, &g2, &empty_policy, &Profile::INITIAL).unwrap();
    assert_eq!(empty_pages.len(), 1);
    assert_eq!(empty_pages[0].rows.len(), 0);
    assert_eq!(empty_pages[0].cost.scanned, 0);

    // Revocation and authority_generation bump mid-pagination both fail closed.
    let q_page1 = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Exact(text_term("knows"))),
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(2),
        cursor: None,
    };
    let p1 = run(&q_page1, &g1, &policy, &Profile::INITIAL).unwrap();
    let cursor = p1.next_cursor.unwrap();

    let mut q_resume = q_page1;
    q_resume.cursor = Some(cursor);

    let bumped = Policy::new(&[1]).with_generation(8);
    assert_eq!(
        run(&q_resume, &g1, &bumped, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
    assert_eq!(
        run(&q_resume, &g2, &bumped, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );

    let revoked = Policy::new(&[]).with_generation(7);
    assert_eq!(
        run(&q_resume, &g1, &revoked, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
    assert_eq!(
        run(&q_resume, &g2, &revoked, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
}

#[test]
fn snapshot_dedup_does_not_shadow_readable_with_hidden() {
    // Regression witness for DEFECT Q-2: hidden assertion with the exact same
    // (record, index) arriving BEFORE a readable assertion must NOT drop it.
    let readable = assertion(1, 10, 0, term(1, 1), term(2, 9), term(3, 2));
    let colliding_hidden = assertion(2, 10, 0, term(1, 8), term(2, 8), term(3, 8));
    let same_graph_dup = readable.clone();

    let g1 = Snapshot::new(vec![readable.clone(), same_graph_dup]);
    let g2 = Snapshot::new(vec![colliding_hidden, readable]);
    assert_eq!(g1.len(), 1);
    assert_eq!(g2.len(), 2);

    let policy = Policy::new(&[1]);
    let q = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("s"), var("o")],
        limit: Some(10),
        cursor: None,
    };

    let pages = assert_query_ni1(&q, &g1, &g2, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].rows.len(), 1);
    assert_eq!(pages[0].rows[0].values, vec![term(1, 1), term(3, 2)]);
}

#[test]
fn query_step_budget_exact_boundary_ignores_hidden_triples() {
    // Stresses #20673 term-index shortest-list selection and #20676 page early-stop
    // with 0 vs 1 vs 500 dense hidden triples sharing identical S/P/O terms.
    let hot_s = text_term("hot_subject");
    let hot_p = text_term("hot_predicate");
    let hot_o = text_term("hot_object");

    let visible = vec![
        assertion(1, 1, 0, hot_s.clone(), hot_p.clone(), text_term("v1")),
        assertion(1, 2, 0, hot_s.clone(), hot_p.clone(), text_term("v2")),
        assertion(1, 3, 0, hot_s.clone(), hot_p.clone(), hot_o.clone()),
        assertion(1, 4, 0, text_term("other"), hot_p.clone(), hot_o.clone()),
        assertion(
            1,
            5,
            0,
            text_term("v1"),
            text_term("link"),
            text_term("end1"),
        ),
        assertion(
            1,
            6,
            0,
            text_term("v2"),
            text_term("link"),
            text_term("end2"),
        ),
    ];

    let mut with_one_hidden = visible.clone();
    with_one_hidden.push(assertion(
        2,
        200,
        0,
        hot_s.clone(),
        hot_p.clone(),
        hot_o.clone(),
    ));

    let mut with_500_hidden = visible.clone();
    for i in 0_u32..500 {
        let g = if i % 2 == 0 { 2 } else { 3 };
        let rec = u8::try_from(100 + (i % 150)).unwrap();
        with_500_hidden.push(assertion(
            g,
            rec,
            i,
            hot_s.clone(),
            hot_p.clone(),
            hot_o.clone(),
        ));
    }

    let g0 = Snapshot::new(visible);
    let g1 = Snapshot::new(with_one_hidden);
    let g500 = Snapshot::new(with_500_hidden);
    let policy = Policy::new(&[1]);

    let queries = [
        // Point lookup over hot terms (exercises term-index tie-breaking + early-stop).
        Query {
            patterns: vec![TriplePattern {
                graph: None,
                subject: Some(TermPattern::Exact(hot_s.clone())),
                predicate: Some(TermPattern::Exact(hot_p.clone())),
                object: Some(TermPattern::Var(var("o"))),
            }],
            projection: vec![var("o")],
            limit: Some(2),
            cursor: None,
        },
        // Object-indexed lookup with shared predicate.
        Query {
            patterns: vec![TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(hot_p.clone())),
                object: Some(TermPattern::Exact(hot_o)),
            }],
            projection: vec![var("s")],
            limit: Some(1),
            cursor: None,
        },
        // 2-pattern join across hot terms.
        Query {
            patterns: vec![
                TriplePattern {
                    graph: None,
                    subject: Some(TermPattern::Exact(hot_s)),
                    predicate: Some(TermPattern::Exact(hot_p)),
                    object: Some(TermPattern::Var(var("mid"))),
                },
                TriplePattern {
                    graph: None,
                    subject: Some(TermPattern::Var(var("mid"))),
                    predicate: Some(TermPattern::Exact(text_term("link"))),
                    object: Some(TermPattern::Var(var("end"))),
                },
            ],
            projection: vec![var("mid"), var("end")],
            limit: Some(1),
            cursor: None,
        },
    ];

    for q in &queries {
        // Measure exact visible step cost across all pages in g0.
        let baseline = assert_query_ni1(q, &g0, &g500, &policy, &Profile::INITIAL).unwrap();
        let exact_max_page_cost = baseline.iter().map(|p| p.cost.scanned).max().unwrap_or(0);
        assert!(exact_max_page_cost > 0);

        // Exhaustive boundary sweep: 0, 1, ..., exact_visible_cost - 1, exact_visible_cost, exact_visible_cost + 1.
        for max_steps in 0..=(exact_max_page_cost + 1) {
            let prof = Profile {
                max_steps,
                ..Profile::INITIAL
            };
            assert_query_ni1(q, &g0, &g1, &policy, &prof).unwrap();
            assert_query_ni1(q, &g0, &g500, &policy, &prof).unwrap();

            // Verify exact boundary flips from BudgetExceeded to Ok at exact_visible_cost on page 1.
            let p1_cost = baseline[0].cost.scanned;
            if max_steps + 1 == p1_cost {
                assert_eq!(
                    run(q, &g500, &policy, &prof),
                    Err(QueryError::BudgetExceeded {
                        scanned: max_steps + 1
                    })
                );
            } else if max_steps == p1_cost {
                let page = run(q, &g500, &policy, &prof).unwrap();
                assert_eq!(page.cost.scanned, p1_cost);
            }
        }
    }
}

#[test]
fn query_multi_hop_no_hidden_bridging_and_no_hidden_degree_leak() {
    let a = text_term("A");
    let b = text_term("B");
    let c = text_term("C");
    let d = text_term("D");
    let h1 = text_term("H1");
    let h2 = text_term("H2");
    let rel = text_term("edge");

    let visible = vec![
        assertion(1, 1, 0, a.clone(), rel.clone(), b.clone()),
        assertion(1, 2, 0, b.clone(), rel.clone(), c.clone()),
        assertion(1, 3, 0, c.clone(), rel.clone(), d.clone()),
    ];

    let mut with_bridges_and_fanout = visible.clone();
    // 2-hop hidden bridge: A -> H1 -> D (would expose (A, D) in 2 hops if leaked!)
    with_bridges_and_fanout.push(assertion(2, 10, 0, a.clone(), rel.clone(), h1.clone()));
    with_bridges_and_fanout.push(assertion(2, 11, 0, h1.clone(), rel.clone(), d.clone()));
    // 3-hop hidden bridge: A -> H1 -> H2 -> C
    with_bridges_and_fanout.push(assertion(2, 12, 0, h1, rel.clone(), h2.clone()));
    with_bridges_and_fanout.push(assertion(2, 13, 0, h2, rel.clone(), c.clone()));
    // 100 hidden fan-out edges attached to visible intermediate vertices A, B, C.
    for i in 0_u32..100 {
        let src = match i % 3 {
            0 => a.clone(),
            1 => b.clone(),
            _ => c.clone(),
        };
        with_bridges_and_fanout.push(assertion(
            3,
            u8::try_from(50 + (i % 100)).unwrap(),
            i,
            src,
            rel.clone(),
            text_term(&format!("fanout_{i}")),
        ));
    }

    let g1 = Snapshot::new(visible);
    let g2 = Snapshot::new(with_bridges_and_fanout);
    let policy = Policy::new(&[1]);

    // 2-hop query: A -> ?x -> ?y
    let two_hop = Query {
        patterns: vec![
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Exact(a.clone())),
                predicate: Some(TermPattern::Exact(rel.clone())),
                object: Some(TermPattern::Var(var("x"))),
            },
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(var("x"))),
                predicate: Some(TermPattern::Exact(rel.clone())),
                object: Some(TermPattern::Var(var("y"))),
            },
        ],
        projection: vec![var("x"), var("y")],
        limit: Some(1),
        cursor: None,
    };

    // 3-hop query: A -> ?x -> ?y -> ?z
    let three_hop = Query {
        patterns: vec![
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Exact(a)),
                predicate: Some(TermPattern::Exact(rel.clone())),
                object: Some(TermPattern::Var(var("x"))),
            },
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(var("x"))),
                predicate: Some(TermPattern::Exact(rel.clone())),
                object: Some(TermPattern::Var(var("y"))),
            },
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(var("y"))),
                predicate: Some(TermPattern::Exact(rel)),
                object: Some(TermPattern::Var(var("z"))),
            },
        ],
        projection: vec![var("x"), var("y"), var("z")],
        limit: Some(1),
        cursor: None,
    };

    let two_pages = assert_query_ni1(&two_hop, &g1, &g2, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(two_pages.len(), 1);
    assert_eq!(two_pages[0].rows.len(), 1);
    assert_eq!(two_pages[0].rows[0].values, vec![b.clone(), c.clone()]);

    let three_pages = assert_query_ni1(&three_hop, &g1, &g2, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(three_pages.len(), 1);
    assert_eq!(three_pages[0].rows.len(), 1);
    assert_eq!(three_pages[0].rows[0].values, vec![b, c, d]);
}

#[test]
fn query_error_indistinguishability_disclose_and_low_disclosure() {
    let visible = vec![
        assertion(1, 1, 0, text_term("s1"), text_term("p"), text_term("o1")),
        assertion(1, 2, 0, text_term("s2"), text_term("p"), text_term("o2")),
        assertion(1, 3, 0, text_term("s3"), text_term("p"), text_term("o3")),
    ];
    let mut with_populated_hidden = visible.clone();
    for i in 0_u32..100 {
        with_populated_hidden.push(assertion(
            2,
            u8::try_from(50 + (i % 100)).unwrap(),
            i,
            text_term("s1"),
            text_term("p"),
            text_term("hidden"),
        ));
    }

    let g1 = Snapshot::new(visible);
    let g2 = Snapshot::new(with_populated_hidden);

    // 1. Under default DiscloseUnauthorized: existing hidden graph(2) and nonexistent
    //    hidden graph(99) produce identical UnauthorizedGraph errors.
    let disclose_policy = Policy::new(&[1]);
    let q_hidden_2 = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(2)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(2),
        cursor: None,
    };
    let q_hidden_99 = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(99)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(2),
        cursor: None,
    };
    let e_present = run(&q_hidden_2, &g2, &disclose_policy, &Profile::INITIAL).unwrap_err();
    let e_absent = run(&q_hidden_2, &g1, &disclose_policy, &Profile::INITIAL).unwrap_err();
    let e_nonexistent = run(&q_hidden_99, &g2, &disclose_policy, &Profile::INITIAL).unwrap_err();
    assert_eq!(e_present, QueryError::UnauthorizedGraph);
    assert_eq!(e_present, e_absent);
    assert_eq!(e_present, e_nonexistent);
    assert_eq!(e_present.to_string(), e_nonexistent.to_string());

    // 2. Under LowDisclosure: naming populated hidden graph(2) is byte-for-byte
    //    indistinguishable from naming an empty/nonexistent readable graph(50),
    //    in both 1-pattern and multi-pattern queries, across all step budgets and page sizes!
    let low_policy = Policy::new(&[1, 50]).low_disclosure();

    let single_hidden = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(2)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Exact(text_term("p"))),
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(2),
        cursor: None,
    };
    let single_empty_readable = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(50)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Exact(text_term("p"))),
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(2),
        cursor: None,
    };

    for limit in [1_u32, 2, 5] {
        for max_steps in [0_u64, 1, 2, 10] {
            let prof = Profile {
                max_steps,
                ..Profile::INITIAL
            };
            let mut qh = single_hidden.clone();
            qh.limit = Some(limit);
            let mut qe = single_empty_readable.clone();
            qe.limit = Some(limit);

            // Paired-world NI-1 on single_hidden across (g1, g2).
            assert_query_ni1(&qh, &g1, &g2, &low_policy, &prof).unwrap();
            // Direct indistinguishability vs nonexistent readable graph on populated g2!
            let r_hidden = run(&qh, &g2, &low_policy, &prof);
            let r_empty = run(&qe, &g2, &low_policy, &prof);
            assert_eq!(r_hidden, r_empty);
            let page = r_hidden.unwrap();
            assert_eq!(page.rows.len(), 0);
            assert!(page.complete);
            assert_eq!(page.cost.scanned, 0);
        }
    }

    // Multi-pattern Case A: unauthorized graph in pattern 0, readable graph in pattern 1.
    let multi_first_hidden = Query {
        patterns: vec![
            TriplePattern {
                graph: Some(graph(2)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: None,
            },
            TriplePattern {
                graph: Some(graph(1)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: Some(TermPattern::Var(var("o"))),
            },
        ],
        projection: vec![var("s"), var("o")],
        limit: Some(2),
        cursor: None,
    };
    let multi_first_empty = Query {
        patterns: vec![
            TriplePattern {
                graph: Some(graph(50)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: None,
            },
            TriplePattern {
                graph: Some(graph(1)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: Some(TermPattern::Var(var("o"))),
            },
        ],
        projection: vec![var("s"), var("o")],
        limit: Some(2),
        cursor: None,
    };
    for max_steps in 0_u64..=5 {
        let prof = Profile {
            max_steps,
            ..Profile::INITIAL
        };
        assert_query_ni1(&multi_first_hidden, &g1, &g2, &low_policy, &prof).unwrap();
        assert_eq!(
            run(&multi_first_hidden, &g2, &low_policy, &prof),
            run(&multi_first_empty, &g2, &low_policy, &prof)
        );
    }

    // Multi-pattern Case B: readable graph in pattern 0 (scans 3 visible assertions),
    // unauthorized graph in pattern 1. Must match nonexistent readable graph across ALL
    // step budgets 0..=5 (BudgetExceeded for 0..=2, Ok empty with cost.scanned == 3 for 3..=5).
    let multi_second_hidden = Query {
        patterns: vec![
            TriplePattern {
                graph: Some(graph(1)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: Some(TermPattern::Var(var("o"))),
            },
            TriplePattern {
                graph: Some(graph(2)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: None,
            },
        ],
        projection: vec![var("s"), var("o")],
        limit: Some(2),
        cursor: None,
    };
    let multi_second_empty = Query {
        patterns: vec![
            TriplePattern {
                graph: Some(graph(1)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: Some(TermPattern::Var(var("o"))),
            },
            TriplePattern {
                graph: Some(graph(50)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: Some(TermPattern::Exact(text_term("p"))),
                object: None,
            },
        ],
        projection: vec![var("s"), var("o")],
        limit: Some(2),
        cursor: None,
    };
    for max_steps in 0_u64..=5 {
        let prof = Profile {
            max_steps,
            ..Profile::INITIAL
        };
        assert_query_ni1(&multi_second_hidden, &g1, &g2, &low_policy, &prof).unwrap();
        let r_hid = run(&multi_second_hidden, &g2, &low_policy, &prof);
        let r_emp = run(&multi_second_empty, &g2, &low_policy, &prof);
        assert_eq!(r_hid, r_emp);
        if max_steps < 3 {
            assert_eq!(
                r_hid,
                Err(QueryError::BudgetExceeded {
                    scanned: max_steps + 1
                })
            );
        } else {
            let page = r_hid.unwrap();
            assert_eq!(page.rows.len(), 0);
            assert_eq!(page.cost.scanned, 3);
        }
    }

    // Cursor mismatch, expiration, and valid-cursor parity under LowDisclosure:
    // unauthorized named graph(2) behaves identically to empty readable graph(50).
    let mut with_bogus_cursor = single_hidden.clone();
    with_bogus_cursor.cursor = Some(Cursor::from_bytes(vec![0xff, 0x00]));
    let mut empty_bogus_cursor = single_empty_readable.clone();
    empty_bogus_cursor.cursor = Some(Cursor::from_bytes(vec![0xff, 0x00]));
    assert_query_ni1(&with_bogus_cursor, &g1, &g2, &low_policy, &Profile::INITIAL).unwrap();
    assert_eq!(
        run(&with_bogus_cursor, &g2, &low_policy, &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );
    assert_eq!(
        run(&with_bogus_cursor, &g2, &low_policy, &Profile::INITIAL),
        run(&empty_bogus_cursor, &g2, &low_policy, &Profile::INITIAL)
    );

    let mut with_expired_cursor = single_hidden.clone();
    with_expired_cursor.cursor = Some(Cursor::new(
        Frontier([0xaa; 32]),
        single_hidden.digest(),
        0,
        1,
    ));
    let mut empty_expired_cursor = single_empty_readable.clone();
    empty_expired_cursor.cursor = Some(Cursor::new(
        Frontier([0xaa; 32]),
        single_empty_readable.digest(),
        0,
        1,
    ));
    assert_query_ni1(
        &with_expired_cursor,
        &g1,
        &g2,
        &low_policy,
        &Profile::INITIAL,
    )
    .unwrap();
    assert_eq!(
        run(&with_expired_cursor, &g2, &low_policy, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
    assert_eq!(
        run(&with_expired_cursor, &g2, &low_policy, &Profile::INITIAL),
        run(&empty_expired_cursor, &g2, &low_policy, &Profile::INITIAL)
    );

    let vis_frontier = g2.visible_frontier(&low_policy);
    let mut with_valid_cursor = single_hidden.clone();
    with_valid_cursor.cursor = Some(Cursor::new(vis_frontier, single_hidden.digest(), 0, 5));
    let mut empty_valid_cursor = single_empty_readable.clone();
    empty_valid_cursor.cursor = Some(Cursor::new(
        vis_frontier,
        single_empty_readable.digest(),
        0,
        5,
    ));
    assert_query_ni1(&with_valid_cursor, &g1, &g2, &low_policy, &Profile::INITIAL).unwrap();
    assert_eq!(
        run(&with_valid_cursor, &g2, &low_policy, &Profile::INITIAL),
        run(&empty_valid_cursor, &g2, &low_policy, &Profile::INITIAL)
    );
}

#[test]
fn nav_path_depth_truncation_ignores_hidden_edges() {
    // Regression witness for LEAK N-1 across max_depth = 0, 1, 2 and all directions.
    let mut g1 = NavGraph::new();
    g1.insert_node(make_node("a", NodeKind::Note, 1)).unwrap();
    g1.insert_node(make_node("b", NodeKind::Note, 2)).unwrap();
    g1.insert_node(make_node("island", NodeKind::Note, 3))
        .unwrap();
    g1.insert_edge(make_edge(EdgeKind::References, "a", "b", 10))
        .unwrap();

    let mut g2 = g1.clone();
    g2.insert_node(make_node("secret_out", NodeKind::Note, 4))
        .unwrap();
    g2.insert_node(make_node("secret_in", NodeKind::Note, 5))
        .unwrap();
    g2.insert_node(make_node("secret_b", NodeKind::Note, 6))
        .unwrap();
    // Hidden outgoing and incoming edges attached to `a` and `b`.
    g2.insert_edge(make_edge(EdgeKind::References, "a", "secret_out", 11))
        .unwrap();
    g2.insert_edge(make_edge(EdgeKind::References, "secret_in", "a", 12))
        .unwrap();
    g2.insert_edge(make_edge(EdgeKind::References, "b", "secret_b", 13))
        .unwrap();
    // Hidden bridge from b to island (must never connect!).
    g2.insert_edge(make_edge(EdgeKind::References, "secret_b", "island", 14))
        .unwrap();

    let can_see = |id: &NodeId| !id.as_str().starts_with("secret_");
    let bounds = Bounds::default();

    // Witness 1: max_depth = 0 on isolated visible node `island` with incoming hidden edge,
    // and on `a` with Direction::In (no visible incoming edges, only hidden `secret_in`).
    for (target, direction) in [
        ("island", Direction::In),
        ("island", Direction::Out),
        ("island", Direction::Both),
        ("a", Direction::In),
    ] {
        let req = Request::new(nid(target), 5).with_direction(direction);
        let res = assert_nav_path_ni1(&g1, &g2, &req, &nid("b"), 0, &can_see, &bounds)
            .unwrap()
            .unwrap();
        assert_eq!(res.steps, None);
        assert_eq!(res.truncated, None);
    }

    // Witness 2: max_depth = 1 from `a` -> `island` via Out:
    // `a -> b` reaches `b` at depth 1; `b` has ONLY hidden outgoing edge `b -> secret_b`,
    // so neither g1 nor g2 should report Bound::Depth(1).
    let req_out = Request::new(nid("a"), 5).with_direction(Direction::Out);
    let res_d1 = assert_nav_path_ni1(&g1, &g2, &req_out, &nid("island"), 1, &can_see, &bounds)
        .unwrap()
        .unwrap();
    assert_eq!(res_d1.steps, None);
    assert_eq!(res_d1.truncated, None);

    // Witness 3: max_depth = 2 from `a` -> `island` via Out & Both (also exercises
    // edge kind filter: Mentions admits nothing from `a`).
    let req_filtered = Request::new(nid("a"), 5)
        .with_direction(Direction::Out)
        .with_edge_kinds([EdgeKind::Mentions]);
    let res_filt = assert_nav_path_ni1(
        &g1,
        &g2,
        &req_filtered,
        &nid("island"),
        0,
        &can_see,
        &bounds,
    )
    .unwrap()
    .unwrap();
    assert_eq!(res_filt.truncated, None);

    for max_depth in [0, 1, 2] {
        for dir in [Direction::Out, Direction::In, Direction::Both] {
            let req = Request::new(nid("a"), 5).with_direction(dir);
            let _ =
                assert_nav_path_ni1(&g1, &g2, &req, &nid("island"), max_depth, &can_see, &bounds)
                    .unwrap();
        }
    }

    // Positive check: when a VISIBLE unvisited deeper neighbor DOES exist (`a -> b`),
    // max_depth = 0 MUST still report Bound::Depth(0).
    let res_visible_depth =
        assert_nav_path_ni1(&g1, &g2, &req_out, &nid("island"), 0, &can_see, &bounds)
            .unwrap()
            .unwrap();
    assert_eq!(
        res_visible_depth.truncated,
        Some(Truncation {
            bound: Bound::Depth,
            limit: 0
        })
    );
}

#[test]
fn nav_all_operations_and_wire_cross_world_ni1() {
    let mut g1 = NavGraph::new();
    for (id, kind, ts) in [
        ("note1", NodeKind::Note, 1),
        ("note2", NodeKind::Note, 2),
        ("note3", NodeKind::Note, 3),
        ("post1", NodeKind::Post, 4),
        ("reply_vis", NodeKind::Reply, 5),
        ("reply_orphan", NodeKind::Reply, 6),
        ("chat1", NodeKind::ChatThread, 7),
        ("ver1", NodeKind::Version, 8),
        ("fork1", NodeKind::Fork, 9),
        ("alice", NodeKind::Actor, 10),
    ] {
        g1.insert_node(make_node(id, kind, ts)).unwrap();
    }
    for e in [
        make_edge(EdgeKind::References, "note2", "note1", 10),
        make_edge(EdgeKind::References, "note1", "note3", 11),
        make_edge(EdgeKind::Contains, "post1", "reply_vis", 12),
        make_edge(EdgeKind::AnchoredTo, "reply_vis", "note1", 13),
        make_edge(EdgeKind::AnchoredTo, "reply_orphan", "note1", 14),
        make_edge(EdgeKind::TalkFor, "chat1", "note1", 15),
        make_edge(EdgeKind::EditedAs, "note1", "ver1", 16),
        make_edge(EdgeKind::ForkedFrom, "fork1", "note1", 17),
        make_edge(EdgeKind::AuthoredBy, "note1", "alice", 18),
    ] {
        g1.insert_edge(e).unwrap();
    }

    let mut g2 = g1.clone();
    for (id, kind, ts) in [
        ("hid_note", NodeKind::Note, 20),
        ("hid_post", NodeKind::Post, 21),
        ("hid_reply", NodeKind::Reply, 22),
        ("hid_chat", NodeKind::ChatThread, 23),
        ("hid_ver", NodeKind::Version, 24),
        ("hid_fork", NodeKind::Fork, 25),
    ] {
        g2.insert_node(make_node(id, kind, ts)).unwrap();
    }
    for e in [
        // Hidden backlinks / neighbors attached directly to visible note1.
        make_edge(EdgeKind::References, "hid_note", "note1", 1),
        make_edge(EdgeKind::References, "note1", "hid_note", 2),
        // Hidden bridge note2 -> hid_note -> note3.
        make_edge(EdgeKind::References, "note2", "hid_note", 3),
        make_edge(EdgeKind::References, "hid_note", "note3", 4),
        // Hidden Reply under visible post1 pointing at note1 (must not leak via hidden reply).
        make_edge(EdgeKind::Contains, "post1", "hid_reply", 5),
        make_edge(EdgeKind::AnchoredTo, "hid_reply", "note1", 6),
        // Hidden Post containing visible reply_orphan (must not surface hid_post!).
        make_edge(EdgeKind::Contains, "hid_post", "reply_orphan", 7),
        // Hidden ChatThread with TalkFor + hidden disputed thread candidate.
        make_edge(EdgeKind::TalkFor, "hid_chat", "note1", 8),
        // Hidden history nodes.
        make_edge(EdgeKind::EditedAs, "note1", "hid_ver", 9),
        make_edge(EdgeKind::ForkedFrom, "hid_fork", "note1", 10),
    ] {
        g2.insert_edge(e).unwrap();
    }
    g2.insert_disputed_thread_candidate(&nid("hid_chat"), &nid("note1"))
        .unwrap();

    let can_see = |id: &NodeId| !id.as_str().starts_with("hid_");

    for bounds in [
        Bounds::default(),
        Bounds {
            max_fanout: 2,
            max_results: 3,
            max_depth: 2,
            max_page_size: 1,
        },
    ] {
        for page_size in [1_usize, 2, 4] {
            let req = Request::new(nid("note1"), page_size).with_authority_generation(3);
            assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, neighbors).unwrap();
            assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, backlinks).unwrap();
            assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, threads_for_object).unwrap();
            assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, history_for_object).unwrap();

            // Verify path across note2 -> note3 (hidden bridge note2->hid_note->note3 must not shorten it!).
            let path_req = Request::new(nid("note2"), page_size).with_direction(Direction::Out);
            let path_out =
                assert_nav_path_ni1(&g1, &g2, &path_req, &nid("note3"), 3, &can_see, &bounds)
                    .unwrap()
                    .unwrap();
            assert_eq!(path_out.steps.as_ref().map(Vec::len), Some(2));
        }

        // Wire JSON + render_text byte-for-byte parity across all 5 ops.
        for op in [
            WireOp::Neighbors,
            WireOp::Backlinks,
            WireOp::ThreadsForObject,
            WireOp::HistoryForObject,
        ] {
            let mut wreq = WireRequest::new(op, "note1");
            wreq.page_size = Some(1);
            assert_wire_ni1(&g1, &g2, &wreq, &can_see, &bounds).unwrap();
        }
        let mut wpath = WireRequest::new(WireOp::Path, "note2");
        wpath.to = Some(String::from("note3"));
        wpath.direction = Some(String::from("out"));
        wpath.max_depth = Some(2);
        assert_wire_ni1(&g1, &g2, &wpath, &can_see, &bounds).unwrap();
    }

    // NotFound parity for hidden vs nonexistent target EVEN WITH invalid cursor!
    let bad_cursor = NavCursor::from_bytes(vec![0xde, 0xad]);
    let req_hidden = Request::new(nid("hid_note"), 5).after(bad_cursor.clone());
    let req_missing = Request::new(nid("does_not_exist"), 5).after(bad_cursor);
    assert_eq!(
        neighbors(&g2, &req_hidden, &can_see, &Bounds::default()),
        Err(NavError::NotFound)
    );
    assert_eq!(
        neighbors(&g2, &req_missing, &can_see, &Bounds::default()),
        Err(NavError::NotFound)
    );
    assert_eq!(
        neighbors(&g1, &req_hidden, &can_see, &Bounds::default()),
        Err(NavError::NotFound)
    );

    // Authority generation bump invalidates NavCursor identically in both worlds.
    let req_g3 = Request::new(nid("note1"), 1).with_authority_generation(3);
    let page1 = neighbors(&g1, &req_g3, &can_see, &Bounds::default()).unwrap();
    let cur = page1.next.unwrap();
    let req_g4 = Request::new(nid("note1"), 1)
        .with_authority_generation(4)
        .after(cur);
    assert_eq!(
        neighbors(&g1, &req_g4, &can_see, &Bounds::default()),
        Err(NavError::CursorExpired)
    );
    assert_eq!(
        neighbors(&g2, &req_g4, &can_see, &Bounds::default()),
        Err(NavError::CursorExpired)
    );
}

#[test]
fn graph_view_build_non_interference() {
    let visible = vec![
        assertion(1, 1, 0, obj_term(1), text_term("links"), obj_term(2)),
        assertion(1, 2, 0, obj_term(2), text_term("links"), obj_term(3)),
        assertion(1, 3, 0, obj_term(3), text_term("links"), obj_term(1)),
        assertion(1, 4, 0, obj_term(1), text_term("title"), text_term("root")),
    ];
    let mut with_hidden = visible.clone();
    for i in 0_u8..25 {
        with_hidden.push(assertion(
            2,
            50 + i,
            0,
            obj_term(1),
            text_term("secret_links"),
            obj_term(100 + i),
        ));
    }

    let g1 = Snapshot::new(visible);
    let g2 = Snapshot::new(with_hidden);
    let policy = Policy::new(&[1]);

    let q = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Var(var("p"))),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("s"), var("p"), var("o")],
        limit: Some(2),
        cursor: None,
    };

    let p1_g1 = run(&q, &g1, &policy, &Profile::INITIAL).unwrap();
    let p1_g2 = run(&q, &g2, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(p1_g1, p1_g2);

    let mut q2 = q.clone();
    q2.cursor = p1_g1.next_cursor.clone();
    let p2_g1 = run(&q2, &g1, &policy, &Profile::INITIAL).unwrap();
    let p2_g2 = run(&q2, &g2, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(p2_g1, p2_g2);

    let view_g1 = GraphView::build(&q, &[p1_g1.clone(), p2_g1], None).unwrap();
    let view_g2 = GraphView::build(&q, &[p1_g2, p2_g2.clone()], None).unwrap();
    // Cross-world page combination succeeds without MixedSnapshots!
    let view_mixed = GraphView::build(&q, &[p1_g1, p2_g2], None).unwrap();

    assert_eq!(view_g1, view_g2);
    assert_eq!(view_g1, view_mixed);
    assert_eq!(view_g1.lines(), view_g2.lines());
    assert_eq!(view_g1.lines(), view_mixed.lines());
}

// ---------------------------------------------------------------------
// 2. Negative / Sanity Meta-Tests (Prove Oracle Rejects Real Leaks).

#[test]
fn oracle_detects_real_leaks_across_all_channels() {
    let policy = Policy::new(&[1]);
    let base_q = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Exact(text_term("a"))),
            predicate: Some(TermPattern::Exact(text_term("p"))),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("o")],
        limit: Some(1),
        cursor: None,
    };

    let row1 = assertion(1, 1, 0, text_term("a"), text_term("p"), text_term("x"));
    let row2 = assertion(1, 2, 0, text_term("a"), text_term("p"), text_term("y"));
    let non_matching_visible =
        assertion(1, 3, 0, text_term("a"), text_term("other"), text_term("z"));

    // Channel 1: Extra visible row in G_2 -> rejected!
    let s1 = Snapshot::new(vec![row1.clone()]);
    let s2_extra_row = Snapshot::new(vec![row1.clone(), row2.clone()]);
    assert!(assert_query_ni1(&base_q, &s1, &s2_extra_row, &policy, &Profile::INITIAL).is_err());

    // Channel 2: Same visible rows returned, but different cost.scanned (simulated leak
    // via extra non-matching visible assertion on the scanned subject index) -> rejected!
    let s2_extra_scan = Snapshot::new(vec![row1.clone(), non_matching_visible]);
    let q_scan_diff = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Exact(text_term("a"))),
            predicate: Some(TermPattern::Exact(text_term("p"))),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("o")],
        limit: Some(5),
        cursor: None,
    };
    let p_a = run(&q_scan_diff, &s1, &policy, &Profile::INITIAL).unwrap();
    let p_b = run(&q_scan_diff, &s2_extra_scan, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(p_a.rows, p_b.rows);
    assert_ne!(p_a.snapshot, p_b.snapshot);
    assert!(
        assert_query_ni1(
            &q_scan_diff,
            &s1,
            &s2_extra_scan,
            &policy,
            &Profile::INITIAL
        )
        .is_err()
    );

    // Channel 3: Global frontier diverges when hidden assertion is added, whereas
    // visible_frontier stays equal (proves naive global frontier would have leaked).
    let s2_hidden = Snapshot::new(vec![
        row1.clone(),
        assertion(2, 99, 0, text_term("h"), text_term("h"), text_term("h")),
    ]);
    assert_ne!(s1.frontier(), s2_hidden.frontier());
    assert_eq!(
        s1.visible_frontier(&policy),
        s2_hidden.visible_frontier(&policy)
    );

    // Channel 4: Cursor byte divergence when authority_generation differs.
    let s_two = Snapshot::new(vec![row1, row2]);
    let c_gen0 = run(
        &base_q,
        &s_two,
        &Policy::new(&[1]).with_generation(0),
        &Profile::INITIAL,
    )
    .unwrap()
    .next_cursor
    .unwrap();
    let c_gen1 = run(
        &base_q,
        &s_two,
        &Policy::new(&[1]).with_generation(1),
        &Profile::INITIAL,
    )
    .unwrap()
    .next_cursor
    .unwrap();
    assert_ne!(c_gen0.as_bytes(), c_gen1.as_bytes());
    let f_dummy = Frontier([0xaa; 32]);
    assert_ne!(f_dummy, s_two.visible_frontier(&policy));

    // Channel 5: navigation::path Bound::Depth divergence when a visible edge is added in G_2.
    let mut nav1 = NavGraph::new();
    nav1.insert_node(make_node("a", NodeKind::Note, 1)).unwrap();
    nav1.insert_node(make_node("b", NodeKind::Note, 2)).unwrap();
    nav1.insert_node(make_node("c", NodeKind::Note, 3)).unwrap();
    let mut nav2 = nav1.clone();
    nav2.insert_edge(make_edge(EdgeKind::References, "a", "b", 10))
        .unwrap();
    let see_all = |_: &NodeId| true;
    let nav_req = Request::new(nid("a"), 5).with_direction(Direction::Out);
    assert!(
        assert_nav_path_ni1(
            &nav1,
            &nav2,
            &nav_req,
            &nid("c"),
            0,
            &see_all,
            &Bounds::default()
        )
        .is_err()
    );

    // Channel 6: DiscloseUnauthorized vs LowDisclosure observable divergence on unauthorized graph.
    let q_unauth = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(2)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: Some(5),
        cursor: None,
    };
    let r_disclose = run(&q_unauth, &s2_hidden, &Policy::new(&[1]), &Profile::INITIAL);
    let r_low = run(
        &q_unauth,
        &s2_hidden,
        &Policy::new(&[1]).low_disclosure(),
        &Profile::INITIAL,
    );
    assert_eq!(r_disclose, Err(QueryError::UnauthorizedGraph));
    assert!(r_low.is_ok());
    assert_ne!(r_disclose, r_low);
}

#[test]
fn worst_case_six_assertion_three_wildcard_pagination_terminates_with_ni1() {
    // Deterministic worst-case boundary for the proptest envelope:
    // 6 distinct visible assertions across readable graphs 1 & 2 with
    // 3 unconstrained wildcard patterns at limit = 1 and max_steps = 10_000
    // yields exactly 6^3 = 216 (< 256) full pages with cross-world cursor
    // resume and strict cursor advancement on every page.
    let visible: Vec<StoredAssertion> = (0_u8..6)
        .map(|i| {
            let gid = if i < 3 { 1 } else { 2 };
            assertion(
                gid,
                i + 1,
                0,
                term(1, i % 4),
                term(2, i % 3),
                term(3, i % 4),
            )
        })
        .collect();

    let mut a1 = visible.clone();
    for i in 0_u8..12 {
        a1.push(assertion(
            3 + (i % 3),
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
            3 + (i % 3),
            80 + i,
            u32::from(i % 3),
            term(1, (i + 1) % 4),
            term(2, (i + 2) % 3),
            term(3, (i + 3) % 4),
        ));
    }
    a2.extend(visible);
    a2.reverse();

    let g1 = Snapshot::new(a1);
    let g2 = Snapshot::new(a2);

    let q = Query {
        patterns: vec![
            TriplePattern {
                graph: None,
                subject: None,
                predicate: None,
                object: None,
            },
            TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(var("x"))),
                predicate: None,
                object: None,
            },
            TriplePattern {
                graph: None,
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

    let policy_disclose = Policy::new(&[1, 2]).with_generation(2);
    let policy_low = Policy::new(&[1, 2]).with_generation(2).low_disclosure();

    let pages_disclose = assert_query_ni1(&q, &g1, &g2, &policy_disclose, &profile)
        .expect("216-page worst-case DiscloseUnauthorized query must terminate cleanly with NI-1");
    assert_eq!(pages_disclose.len(), 216);
    for (idx, page) in pages_disclose.iter().enumerate() {
        assert_eq!(page.rows.len(), 1);
        if idx + 1 < 216 {
            assert!(!page.complete);
            assert!(page.next_cursor.is_some());
        } else {
            assert!(page.complete);
            assert!(page.next_cursor.is_none());
        }
    }

    let pages_low = assert_query_ni1(&q, &g1, &g2, &policy_low, &profile)
        .expect("216-page worst-case LowDisclosure query must terminate cleanly with NI-1");
    assert_eq!(pages_low, pages_disclose);
}

// ---------------------------------------------------------------------
// 3. Randomized Proptest Paired-World Adversarial Suites (256 cases).

#[derive(Debug, Clone)]
struct AssertionSpec {
    graph_id: u8,
    record_id: u8,
    index: u32,
    s: u8,
    p: u8,
    o: u8,
}

impl AssertionSpec {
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

fn assertion_spec_strategy(
    graph_range: std::ops::RangeInclusive<u8>,
) -> impl Strategy<Value = AssertionSpec> {
    (graph_range, 0_u8..12, 0_u32..4, 0_u8..4, 0_u8..3, 0_u8..4).prop_map(
        |(graph_id, record_id, index, s, p, o)| AssertionSpec {
            graph_id,
            record_id,
            index,
            s,
            p,
            o,
        },
    )
}

fn term_pat_strategy(tag: u64, val_max: u8) -> impl Strategy<Value = Option<TermPattern>> {
    prop_oneof![
        Just(None),
        (0_u8..val_max).prop_map(move |v| Some(TermPattern::Exact(term(tag, v)))),
        prop_oneof![Just("x"), Just("y"), Just("z")]
            .prop_map(|name| Some(TermPattern::Var(var(name)))),
    ]
}

fn triple_pattern_strategy() -> impl Strategy<Value = TriplePattern> {
    (
        prop_oneof![Just(None), (1_u8..=5).prop_map(|g| Some(graph(g))),],
        term_pat_strategy(1, 4),
        term_pat_strategy(2, 3),
        term_pat_strategy(3, 4),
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
    fn proptest_query_paired_world_non_interference(
        // Bound visible assertions to <= 6 so even worst-case 3 unconstrained
        // wildcard patterns at limit = 1 and max_steps = 10_000 produce at most
        // 6^3 = 216 (< 256) pages and terminate deterministically across seeds.
        visible in prop::collection::vec(assertion_spec_strategy(1..=2), 0..=6),
        hidden1 in prop::collection::vec(assertion_spec_strategy(3..=5), 0..20),
        hidden2 in prop::collection::vec(assertion_spec_strategy(3..=5), 0..24),
        reverse_g2 in any::<bool>(),
        patterns in prop::collection::vec(triple_pattern_strategy(), 1..=3),
        limit in 1_u32..=4,
        max_steps in prop_oneof![0_u64..=8, 9_u64..=40, Just(10_000_u64)],
        low_disclosure in any::<bool>(),
        generation in 0_u64..4,
    ) {
        let mut a1: Vec<StoredAssertion> = visible.iter().map(AssertionSpec::build).collect();
        a1.extend(hidden1.iter().map(AssertionSpec::build));

        let mut a2: Vec<StoredAssertion> = hidden2.iter().map(AssertionSpec::build).collect();
        a2.extend(visible.iter().map(AssertionSpec::build));
        if reverse_g2 {
            a2.reverse();
        }

        let g1 = Snapshot::new(a1);
        let g2 = Snapshot::new(a2);

        let mut policy = Policy::new(&[1, 2]).with_generation(generation);
        if low_disclosure {
            policy = policy.low_disclosure();
        }

        // Project all variables mentioned by `patterns`.
        let mut proj = Vec::new();
        for name in ["x", "y", "z"] {
            let v = var(name);
            if patterns.iter().any(|p| {
                [&p.subject, &p.predicate, &p.object]
                    .into_iter()
                    .any(|pos| matches!(pos, Some(TermPattern::Var(found)) if found == &v))
            }) {
                proj.push(v);
            }
        }

        let q = Query {
            patterns,
            projection: proj,
            limit: Some(limit),
            cursor: None,
        };
        let profile = Profile {
            page_default: 3,
            row_ceiling: 4,
            max_steps,
        };

        let check = assert_query_ni1(&q, &g1, &g2, &policy, &profile);
        prop_assert!(check.is_ok(), "NI-1 violation: {:?}", check.err());
    }

    #[test]
    fn proptest_navigation_paired_world_non_interference(
        vis_edges in prop::collection::vec((0_usize..5, 0_usize..5, 0_u64..20), 0..12),
        hid1_edges in prop::collection::vec((0_usize..8, 0_usize..8, 0_u64..20), 0..14),
        hid2_edges in prop::collection::vec((0_usize..8, 0_usize..8, 0_u64..20), 0..16),
        target_idx in 0_usize..5,
        to_idx in 0_usize..5,
        dir_idx in 0_u8..3,
        max_depth in 0_usize..=3,
        max_fanout in 1_usize..=4,
        max_results in 1_usize..=6,
        page_size in 1_usize..=3,
        use_filter in any::<bool>(),
    ) {
        let vis_names = ["v0", "v1", "v2", "v3", "v4"];
        let all_names = ["v0", "v1", "v2", "v3", "v4", "h0", "h1", "h2"];

        let build_nav = |hid_edges: &[(usize, usize, u64)]| -> NavGraph {
            let mut g = NavGraph::new();
            for (i, name) in all_names.iter().enumerate() {
                g.insert_node(make_node(name, NodeKind::Note, (i + 1) as u64)).unwrap();
            }
            for &(u, v, ts) in &vis_edges {
                let kind = if ts % 2 == 0 { EdgeKind::References } else { EdgeKind::Mentions };
                let _ = g.insert_edge(make_edge(kind, vis_names[u], vis_names[v], ts + 1));
            }
            for &(u, v, ts) in hid_edges {
                // Only add edges touching at least one hidden node so Vis(G_1) == Vis(G_2).
                if u >= 5 || v >= 5 {
                    let kind = if ts % 2 == 0 { EdgeKind::References } else { EdgeKind::Mentions };
                    let _ = g.insert_edge(make_edge(kind, all_names[u], all_names[v], ts + 1));
                }
            }
            g
        };

        let g1 = build_nav(&hid1_edges);
        let g2 = build_nav(&hid2_edges);
        let can_see = |id: &NodeId| id.as_str().starts_with('v');

        let direction = match dir_idx {
            0 => Direction::Out,
            1 => Direction::In,
            _ => Direction::Both,
        };
        let bounds = Bounds {
            max_fanout,
            max_results,
            max_depth,
            max_page_size: 4,
        };
        let mut req = Request::new(nid(vis_names[target_idx]), page_size).with_direction(direction);
        if use_filter {
            req = req.with_edge_kinds([EdgeKind::References]);
        }

        prop_assert!(assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, neighbors).is_ok());
        prop_assert!(assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, backlinks).is_ok());
        prop_assert!(assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, threads_for_object).is_ok());
        prop_assert!(assert_nav_page_ni1(&g1, &g2, &req, &can_see, &bounds, history_for_object).is_ok());
        prop_assert!(
            assert_nav_path_ni1(&g1, &g2, &req, &nid(vis_names[to_idx]), max_depth, &can_see, &bounds)
                .is_ok()
        );
    }
}
