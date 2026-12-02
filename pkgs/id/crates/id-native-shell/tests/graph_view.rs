//! Graph viewer command (slice A-GRAPH-9126-02, issue #10235).
//!
//! Oracle: **golden** plus an exact row-set comparison. The command reads
//! a cyclic fixture through the authorized paged query API; its drawn
//! lines must show the back reference, the provenance and the reference
//! nothing readable describes, and its edge set must equal the rows of
//! the pages it read. A page budget that leaves rows unread, and a query
//! that stops over its step budget, must both read as incomplete.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_const_for_fn
)]

use std::collections::BTreeSet;

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable,
};
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::graph::view::{Completeness, term_label};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_native_shell::commands::graph_view::{GraphViewCommandError, run_graph_view};

const TEXT: u64 = 1;
const READABLE: u8 = 1;
const HIDDEN: u8 = 2;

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

/// a -> b -> c -> a, c -> d (with evidence, nothing describes d), a's
/// title, and b -> e in a graph the caller may not read.
fn fixture() -> Vec<StoredAssertion> {
    let edge = |g: u8, r: u8, s: Term, p: &str, o: Term, source: Option<u8>| StoredAssertion {
        record: record(r),
        index: 0,
        graph: graph(g),
        triple: Triple::new(s, text(p), o),
        source_record: source.map(record),
    };
    vec![
        edge(READABLE, 1, obj(0xa1), "links", obj(0xa2), None),
        edge(READABLE, 2, obj(0xa2), "links", obj(0xa3), None),
        edge(READABLE, 3, obj(0xa3), "links", obj(0xa1), None),
        edge(READABLE, 4, obj(0xa3), "links", obj(0xa4), Some(9)),
        edge(READABLE, 5, obj(0xa1), "title", text("Alpha"), None),
        edge(HIDDEN, 6, obj(0xa2), "links", obj(0xa5), None),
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

fn edges_query(limit: u32, graph_name: Option<LogicalGraphId>) -> Query {
    Query {
        patterns: vec![TriplePattern {
            graph: graph_name,
            subject: Some(TermPattern::Var(var("s"))),
            predicate: Some(TermPattern::Var(var("p"))),
            object: Some(TermPattern::Var(var("o"))),
        }],
        projection: vec![var("s"), var("p"), var("o")],
        limit: Some(limit),
        cursor: None,
    }
}

#[test]
fn golden_cyclic_view_drawn_from_paged_reads() {
    let snapshot = Snapshot::new(fixture());
    let report = run_graph_view(
        &edges_query(2, None),
        &snapshot,
        &Only(READABLE),
        &Profile::INITIAL,
        16,
    )
    .unwrap();
    assert!(report.pages.len() > 1, "the read must span pages");
    assert!(report.is_complete());

    let (a, b, c, d) = (
        term_label(&obj(0xa1)),
        term_label(&obj(0xa2)),
        term_label(&obj(0xa3)),
        term_label(&obj(0xa4)),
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
    assert_eq!(report.lines(), want);
}

#[test]
fn drawn_edges_equal_the_authorized_rows() {
    let snapshot = Snapshot::new(fixture());
    let report = run_graph_view(
        &edges_query(2, None),
        &snapshot,
        &Only(READABLE),
        &Profile::INITIAL,
        16,
    )
    .unwrap();
    let drawn: BTreeSet<_> = report
        .view
        .edges
        .iter()
        .map(|e| (*e.id.record.content_id().digest(), e.id.index))
        .collect();
    let rows: BTreeSet<_> = report
        .pages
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
    assert_eq!(drawn, rows);
    assert_eq!(drawn, readable);
    assert!(report.view.nodes.iter().all(|n| n.term != obj(0xa5)));
}

#[test]
fn a_page_budget_that_leaves_rows_reads_as_truncated() {
    let snapshot = Snapshot::new(fixture());
    let report = run_graph_view(
        &edges_query(2, None),
        &snapshot,
        &Only(READABLE),
        &Profile::INITIAL,
        1,
    )
    .unwrap();
    assert_eq!(report.pages.len(), 1);
    assert!(!report.is_complete());
    assert_eq!(report.view.completeness, Completeness::Truncated);
    let lines = report.lines();
    assert_eq!(lines[1], "incomplete: more rows follow");
    assert!(lines.iter().any(|l| l.contains("(not loaded)")));
    assert!(!lines.iter().any(|l| l.contains("(no readable assertions)")));
}

#[test]
fn an_over_budget_query_reads_as_stopped() {
    let snapshot = Snapshot::new(fixture());
    let tight = Profile {
        max_steps: 1,
        ..Profile::INITIAL
    };
    let report = run_graph_view(
        &edges_query(100, None),
        &snapshot,
        &Only(READABLE),
        &tight,
        16,
    )
    .unwrap();
    let Completeness::Stopped { scanned } = report.view.completeness else {
        panic!(
            "expected a stopped view, got {:?}",
            report.view.completeness
        );
    };
    assert!(!report.is_complete());
    assert_eq!(
        report.lines()[1],
        format!("incomplete: stopped over budget after {scanned} steps")
    );
}

#[test]
fn a_query_naming_an_unreadable_graph_is_refused() {
    let snapshot = Snapshot::new(fixture());
    let err = run_graph_view(
        &edges_query(100, Some(graph(HIDDEN))),
        &snapshot,
        &Only(READABLE),
        &Profile::INITIAL,
        16,
    )
    .unwrap_err();
    assert_eq!(
        err,
        GraphViewCommandError::Query(QueryError::UnauthorizedGraph)
    );
}

#[test]
fn a_zero_page_budget_is_refused() {
    let snapshot = Snapshot::new(fixture());
    let err = run_graph_view(
        &edges_query(100, None),
        &snapshot,
        &Only(READABLE),
        &Profile::INITIAL,
        0,
    )
    .unwrap_err();
    assert_eq!(err, GraphViewCommandError::NoPages);
}
