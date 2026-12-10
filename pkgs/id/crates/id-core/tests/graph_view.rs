//! Bounded graph view over query pages (slice A-GRAPH-9126-02, issue
//! #10235; design part A §5, statements S5.9 and S5.12).
//!
//! Oracle: **golden** plus an independent row-set comparison. A golden
//! cyclic fixture with a reference nothing describes, a provenance link
//! and a graph the caller may not read must render with a visible back
//! reference, the provenance, the unresolved state and no hidden row;
//! the view's edge set must equal the authorized `QueryPage` rows,
//! checked against the readable assertions picked out here independently.
//! Removing the marked back references must leave the graph acyclic
//! (checked with this file's own topological sort), and every marked edge
//! must really close a cycle. Truncated and over-budget queries must say
//! so instead of reading as complete.
//!
//! This suite includes the graph modules and their dependencies by path.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_const_for_fn
)]

#[path = "../src/canonical_cbor.rs"]
#[allow(dead_code)]
mod canonical_cbor;

#[path = "../src/id_shape.rs"]
#[allow(dead_code)]
mod id_shape;

#[path = "../src/signed_envelope.rs"]
#[allow(dead_code)]
mod signed_envelope;

#[path = "../src/hash_profile.rs"]
#[allow(dead_code)]
mod hash_profile;

#[path = "../src/graph/term.rs"]
#[allow(dead_code)]
mod term;

#[path = "../src/graph/cursor.rs"]
#[allow(dead_code)]
mod cursor;

#[path = "../src/graph/query.rs"]
#[allow(dead_code)]
mod query;

#[path = "../src/graph/view.rs"]
mod view;

use std::collections::{BTreeMap, BTreeSet};

use id_shape::{ContentId, HashProfile};
use query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable, run,
};
use signed_envelope::{EnvelopeId, LogicalGraphId};
use term::{ObjectRef, Term, Triple};
use view::{Completeness, GraphView, NodeState, ViewError, term_label};

// ---------------------------------------------------------------------
// Fixture.

const TEXT: u64 = 1;

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn obj(n: u8) -> Term {
    Term::Object(ObjectRef::Content(ContentId::new(
        HashProfile::RawBlake3_256,
        [n; 32],
    )))
}

fn text(s: &str) -> Term {
    Term::typed(TEXT, s.as_bytes().to_vec())
}

const A: u8 = 0xa1;
const B: u8 = 0xa2;
const C: u8 = 0xa3;
const D: u8 = 0xa4;
const E: u8 = 0xa5;
const READABLE: u8 = 1;
const HIDDEN: u8 = 2;

/// a -> b -> c -> a (a cycle), c -> d (nothing describes d), a's title,
/// and b -> e in a graph the caller may not read.
fn fixture() -> Vec<StoredAssertion> {
    let edge = |g: u8, r: u8, s: Term, p: &str, o: Term, source: Option<u8>| StoredAssertion {
        record: record(r),
        index: 0,
        graph: graph(g),
        triple: Triple::new(s, text(p), o),
        source_record: source.map(record),
    };
    vec![
        edge(READABLE, 1, obj(A), "links", obj(B), None),
        edge(READABLE, 2, obj(B), "links", obj(C), None),
        edge(READABLE, 3, obj(C), "links", obj(A), None),
        edge(READABLE, 4, obj(C), "links", obj(D), Some(9)),
        edge(READABLE, 5, obj(A), "title", text("Alpha"), None),
        edge(HIDDEN, 6, obj(B), "links", obj(E), None),
    ]
}

struct Only(u8);

impl GraphReadPolicy for Only {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        g.as_bytes()[0] == self.0
    }
}

fn var(name: &str) -> Variable {
    Variable::new(name).unwrap()
}

fn edges_query(limit: u32) -> Query {
    Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Var(var("p"))),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("s"), var("p"), var("o")],
        limit: Some(limit),
        cursor: None,
    }
}

fn all_pages(mut q: Query, snapshot: &Snapshot) -> Vec<QueryPage> {
    let mut pages = Vec::new();
    loop {
        let page = run(&q, snapshot, &Only(READABLE), &Profile::INITIAL).unwrap();
        let next = page.next_cursor.clone();
        pages.push(page);
        match next {
            Some(cursor) => q.cursor = Some(cursor),
            None => return pages,
        }
    }
}

fn node_of(view: &GraphView, term: &Term) -> usize {
    view.nodes
        .iter()
        .position(|n| &n.term == term)
        .unwrap_or_else(|| panic!("no node for {}", term_label(term)))
}

fn complete_view() -> GraphView {
    let snapshot = Snapshot::new(fixture());
    let pages = all_pages(edges_query(100), &snapshot);
    GraphView::build(&edges_query(100), &pages, None).unwrap()
}

// ---------------------------------------------------------------------
// Independent checks.

/// Kahn's algorithm over the non-back edges: true when acyclic.
fn acyclic_without_back_references(view: &GraphView) -> bool {
    let n = view.nodes.len();
    let mut indegree = vec![0usize; n];
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for e in view.edges.iter().filter(|e| !e.back_reference) {
        indegree[e.target.0] += 1;
        out.entry(e.source.0).or_default().push(e.target.0);
    }
    let mut ready: Vec<usize> = (0..n).filter(|&i| indegree[i] == 0).collect();
    let mut seen = 0;
    while let Some(node) = ready.pop() {
        seen += 1;
        for &t in out.get(&node).map_or(&[][..], Vec::as_slice) {
            indegree[t] -= 1;
            if indegree[t] == 0 {
                ready.push(t);
            }
        }
    }
    seen == n
}

/// Whether `to` is reachable from `from` over any edges.
fn reachable(view: &GraphView, from: usize, to: usize) -> bool {
    let mut seen = BTreeSet::from([from]);
    let mut todo = vec![from];
    while let Some(node) = todo.pop() {
        if node == to {
            return true;
        }
        for e in view.edges.iter().filter(|e| e.source.0 == node) {
            if seen.insert(e.target.0) {
                todo.push(e.target.0);
            }
        }
    }
    false
}

// ---------------------------------------------------------------------
// Tests.

#[test]
fn edge_set_equals_the_authorized_rows() {
    let snapshot = Snapshot::new(fixture());
    let pages = all_pages(edges_query(100), &snapshot);
    let view = GraphView::build(&edges_query(100), &pages, None).unwrap();

    let shown: BTreeSet<_> = view
        .edges
        .iter()
        .map(|e| (*e.id.record.content_id().digest(), e.id.index))
        .collect();
    let rows: BTreeSet<_> = pages
        .iter()
        .flat_map(|p| &p.rows)
        .map(|r| {
            (
                *r.matched[0].record.content_id().digest(),
                r.matched[0].index,
            )
        })
        .collect();
    let readable: BTreeSet<_> = fixture()
        .iter()
        .filter(|a| a.graph == graph(READABLE))
        .map(|a| (*a.record.content_id().digest(), a.index))
        .collect();
    assert_eq!(shown, rows);
    assert_eq!(shown, readable);
    assert_eq!(view.edges.len(), 5);

    // Every edge is the triple its assertion signed.
    let by_record: BTreeMap<_, _> = fixture()
        .into_iter()
        .map(|a| (*a.record.content_id().digest(), a))
        .collect();
    for e in &view.edges {
        let a = &by_record[e.id.record.content_id().digest()];
        assert_eq!(view.nodes[e.source.0].term, a.triple.subject);
        assert_eq!(e.predicate, a.triple.predicate);
        assert_eq!(view.nodes[e.target.0].term, a.triple.object);
        assert_eq!(e.source_record, a.source_record);
    }
    // Nothing from the unreadable graph, not even as a node.
    assert!(view.nodes.iter().all(|n| n.term != obj(E)));
}

#[test]
fn cycles_are_marked_and_only_real_cycles() {
    let view = complete_view();
    let marked: Vec<_> = view.edges.iter().filter(|e| e.back_reference).collect();
    assert_eq!(marked.len(), 1, "one cycle, one back reference");
    assert!(acyclic_without_back_references(&view));
    for e in marked {
        assert!(
            reachable(&view, e.target.0, e.source.0),
            "a marked edge must close a cycle"
        );
    }
    let back = view.edges.iter().find(|e| e.back_reference).unwrap();
    assert_eq!(view.nodes[back.source.0].term, obj(C));
    assert_eq!(view.nodes[back.target.0].term, obj(A));
}

#[test]
fn node_states_say_what_the_view_knows() {
    let view = complete_view();
    let state = |t: &Term| view.nodes[node_of(&view, t)].state;
    assert_eq!(state(&obj(A)), NodeState::Expanded);
    assert_eq!(state(&obj(B)), NodeState::Expanded);
    assert_eq!(state(&obj(C)), NodeState::Expanded);
    assert_eq!(state(&obj(D)), NodeState::NoReadableAssertions);
    assert_eq!(state(&text("Alpha")), NodeState::Literal);
    assert_eq!(view.completeness, Completeness::Complete);
}

#[test]
fn golden_rendering() {
    let view = complete_view();
    let (a, b, c, d) = (
        term_label(&obj(A)),
        term_label(&obj(B)),
        term_label(&obj(C)),
        term_label(&obj(D)),
    );
    let want = vec![
        "graph view: 5 nodes, 5 edges, readable rows only".to_owned(),
        "complete".to_owned(),
        a.clone(),
        format!("  -\"links\"-> {b}  [record 01010101#0]"),
        format!("    -\"links\"-> {c}  [record 02020202#0]"),
        format!("      -\"links\"-> cycle back to {a}  [record 03030303#0]"),
        format!(
            "      -\"links\"-> {d} (no readable assertions)  [record 04040404#0, source 09090909]"
        ),
        "  -\"title\"-> \"Alpha\"  [record 05050505#0]".to_owned(),
    ];
    assert_eq!(view.lines(), want);
}

#[test]
fn paging_does_not_change_the_view() {
    let snapshot = Snapshot::new(fixture());
    let paged = all_pages(edges_query(2), &snapshot);
    assert!(paged.len() > 1, "the fixture must span pages");
    let view = GraphView::build(&edges_query(2), &paged, None).unwrap();
    assert_eq!(view, complete_view());
}

#[test]
fn a_truncated_page_never_reads_as_complete() {
    let snapshot = Snapshot::new(fixture());
    let first = run(
        &edges_query(2),
        &snapshot,
        &Only(READABLE),
        &Profile::INITIAL,
    )
    .unwrap();
    assert!(!first.complete);
    let view = GraphView::build(&edges_query(2), &[first], None).unwrap();
    assert_eq!(view.completeness, Completeness::Truncated);
    assert_eq!(view.lines()[1], "incomplete: more rows follow");
    for node in &view.nodes {
        assert_ne!(
            node.state,
            NodeState::NoReadableAssertions,
            "an unfinished result cannot say a reference has nothing"
        );
    }
    assert!(
        view.nodes.iter().any(|n| n.state == NodeState::NotLoaded),
        "the first page points at something it has not loaded"
    );
    assert!(view.lines().iter().any(|l| l.contains("(not loaded)")));
}

#[test]
fn an_over_budget_query_is_shown_as_stopped() {
    let snapshot = Snapshot::new(fixture());
    let tight = Profile {
        max_steps: 1,
        ..Profile::INITIAL
    };
    let err = run(&edges_query(100), &snapshot, &Only(READABLE), &tight).unwrap_err();
    let QueryError::BudgetExceeded { scanned } = err else {
        panic!("expected a budget stop, got {err:?}");
    };
    let view = GraphView::build(&edges_query(100), &[], Some(&err)).unwrap();
    assert_eq!(view.completeness, Completeness::Stopped { scanned });
    assert_eq!(view.edges, Vec::<view::ViewEdge>::new());
    assert_eq!(
        view.lines()[1],
        format!("incomplete: stopped over budget after {scanned} steps")
    );
}

#[test]
fn queries_that_do_not_name_edges_are_refused() {
    let snapshot = Snapshot::new(fixture());
    let mut two = edges_query(100);
    two.patterns.push(two.patterns[0].clone());
    assert_eq!(
        GraphView::build(&two, &[], None).unwrap_err(),
        ViewError::NotOnePattern
    );

    let mut wildcard = edges_query(100);
    wildcard.patterns[0].predicate = None;
    wildcard.projection = vec![var("s"), var("o")];
    let pages = all_pages(wildcard.clone(), &snapshot);
    assert_eq!(
        GraphView::build(&wildcard, &pages, None).unwrap_err(),
        ViewError::PositionNotShown("predicate")
    );

    // A fixed predicate is shown from the pattern itself.
    let mut fixed = edges_query(100);
    fixed.patterns[0].predicate = Some(TermPattern::Exact(text("links")));
    fixed.projection = vec![var("s"), var("o")];
    let pages = all_pages(fixed.clone(), &snapshot);
    let view = GraphView::build(&fixed, &pages, None).unwrap();
    assert_eq!(view.edges.len(), 4);
    assert!(view.edges.iter().all(|e| e.predicate == text("links")));
}

#[test]
fn pages_from_different_snapshots_are_refused() {
    let one = Snapshot::new(fixture());
    let mut fewer = fixture();
    fewer.remove(0);
    let other = Snapshot::new(fewer);
    let a = run(&edges_query(100), &one, &Only(READABLE), &Profile::INITIAL).unwrap();
    let b = run(
        &edges_query(100),
        &other,
        &Only(READABLE),
        &Profile::INITIAL,
    )
    .unwrap();
    assert_eq!(
        GraphView::build(&edges_query(100), &[a.clone(), b], None).unwrap_err(),
        ViewError::MixedSnapshots
    );
    assert_eq!(
        GraphView::build(&edges_query(100), &[a.clone(), a], None).unwrap_err(),
        ViewError::PageAfterComplete
    );
}

#[test]
fn labels_cannot_drive_a_terminal() {
    let hostile = text("ok\u{1b}]52;c;x\u{7}\u{1b}[2J\nmore");
    let label = term_label(&hostile);
    assert!(!label.chars().any(char::is_control), "{label:?}");
    let long = text(&"x".repeat(200));
    assert_eq!(term_label(&long).chars().count(), view::LABEL_CHARS + 2);
    assert_eq!(term_label(&Term::typed(TEXT, vec![0xff, 0x00])), "0xff00");
}
