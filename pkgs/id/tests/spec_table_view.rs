//! Spec-derived test table for `id_core::graph::view` (#20793, #20785).
//!
//! Covers label length constants, `ViewError` invariants, `GraphView::build`
//! over complete/truncated/stopped query pages, cycle back-reference marking,
//! node states (`Expanded`, `Literal`, `NoReadableAssertions`, `NotLoaded`),
//! and plain-text rendering via `lines` and `term_label`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::Frontier;
use id_core::graph::query::{
    Cost, GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, StoredAssertion,
    TermPattern, TriplePattern, Variable, run,
};
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::graph::view::{
    Completeness, GraphView, LABEL_CHARS, NodeState, ViewError, term_label,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct AllowAll;

impl GraphReadPolicy for AllowAll {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        true
    }
}

fn graph(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn env_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn obj_term(seed: u8) -> Term {
    Term::Object(ObjectRef::Envelope(env_id(seed)))
}

fn lit(text: &str) -> Term {
    Term::typed(1, text.as_bytes().to_vec())
}

fn one_pattern_query(g: LogicalGraphId) -> Query {
    let s = Variable::new("s").unwrap();
    let p = Variable::new("p").unwrap();
    let o = Variable::new("o").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: Some(TermPattern::Var(p.clone())),
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![s, p, o],
        limit: Some(10),
        cursor: None,
    }
}

#[test]
fn view_constants_and_error_display_table() {
    assert_eq!(LABEL_CHARS, 48);
    let errors = [
        ViewError::NotOnePattern,
        ViewError::PositionNotShown("subject"),
        ViewError::RowShape,
        ViewError::MixedSnapshots,
        ViewError::PageAfterComplete,
    ];
    for err in errors {
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn view_build_rejects_invalid_queries_and_page_sequences() {
    let g = graph(1);
    let empty_q = Query {
        patterns: vec![],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert_eq!(
        GraphView::build(&empty_q, &[], None).unwrap_err(),
        ViewError::NotOnePattern
    );

    let wildcard_q = Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: None,
            predicate: Some(TermPattern::Exact(lit("p"))),
            object: Some(TermPattern::Exact(lit("o"))),
        }],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert_eq!(
        GraphView::build(&wildcard_q, &[], None).unwrap_err(),
        ViewError::PositionNotShown("subject")
    );

    let q = one_pattern_query(g);
    let page_a = QueryPage {
        rows: vec![],
        next_cursor: None,
        snapshot: Frontier([1u8; 32]),
        complete: true,
        cost: Cost {
            scanned: 0,
            returned: 0,
        },
    };
    let page_b = QueryPage {
        rows: vec![],
        next_cursor: None,
        snapshot: Frontier([2u8; 32]),
        complete: true,
        cost: Cost {
            scanned: 0,
            returned: 0,
        },
    };
    assert_eq!(
        GraphView::build(&q, &[page_a.clone(), page_b], None).unwrap_err(),
        ViewError::MixedSnapshots
    );
    assert_eq!(
        GraphView::build(&q, &[page_a.clone(), page_a], None).unwrap_err(),
        ViewError::PageAfterComplete
    );
}

#[test]
fn view_build_complete_cycle_node_states_and_rendering() {
    let g = graph(1);
    let a = obj_term(1);
    let b = obj_term(2);
    let dangling = obj_term(3);
    let pred = lit("links");
    let literal_val = lit("hello-world");

    let snap = Snapshot::new(vec![
        StoredAssertion {
            record: env_id(10),
            index: 0,
            graph: g,
            triple: Triple::new(a.clone(), pred.clone(), b.clone()),
            source_record: None,
        },
        StoredAssertion {
            record: env_id(10),
            index: 1,
            graph: g,
            triple: Triple::new(b.clone(), pred.clone(), a.clone()),
            source_record: None,
        },
        StoredAssertion {
            record: env_id(11),
            index: 0,
            graph: g,
            triple: Triple::new(a.clone(), lit("label"), literal_val.clone()),
            source_record: None,
        },
        StoredAssertion {
            record: env_id(12),
            index: 0,
            graph: g,
            triple: Triple::new(a.clone(), pred, dangling.clone()),
            source_record: None,
        },
    ]);

    let q = one_pattern_query(g);
    let page = run(&q, &snap, &AllowAll, &Profile::INITIAL).unwrap();
    assert!(page.complete);

    let view = GraphView::build(&q, &[page], None).unwrap();
    assert_eq!(view.completeness, Completeness::Complete);
    assert_eq!(view.edges.len(), 4);
    assert!(view.edges.iter().any(|e| e.back_reference));

    let state_of = |term: &Term| {
        view.nodes
            .iter()
            .find(|n| &n.term == term)
            .map(|n| n.state)
            .unwrap()
    };
    assert_eq!(state_of(&a), NodeState::Expanded);
    assert_eq!(state_of(&b), NodeState::Expanded);
    assert_eq!(state_of(&literal_val), NodeState::Literal);
    assert_eq!(state_of(&dangling), NodeState::NoReadableAssertions);
    assert!(!view.lines().is_empty());
    assert!(!term_label(&literal_val).is_empty());
}

#[test]
fn view_build_truncated_and_stopped_completeness_and_not_loaded_state() {
    let g = graph(2);
    let a = obj_term(1);
    let dangling = obj_term(9);
    let snap = Snapshot::new(vec![
        StoredAssertion {
            record: env_id(20),
            index: 0,
            graph: g,
            triple: Triple::new(a.clone(), lit("refs"), dangling.clone()),
            source_record: None,
        },
        StoredAssertion {
            record: env_id(21),
            index: 0,
            graph: g,
            triple: Triple::new(a, lit("refs"), obj_term(10)),
            source_record: None,
        },
    ]);

    let mut q = one_pattern_query(g);
    q.limit = Some(1);
    let page = run(&q, &snap, &AllowAll, &Profile::INITIAL).unwrap();
    assert!(!page.complete);

    let trunc = GraphView::build(&q, std::slice::from_ref(&page), None).unwrap();
    assert_eq!(trunc.completeness, Completeness::Truncated);
    let target_state = trunc
        .nodes
        .iter()
        .find(|n| n.term == dangling)
        .map(|n| n.state)
        .unwrap();
    assert_eq!(target_state, NodeState::NotLoaded);

    let budget_err = QueryError::BudgetExceeded { scanned: 7 };
    let stopped = GraphView::build(&q, &[page], Some(&budget_err)).unwrap();
    assert_eq!(stopped.completeness, Completeness::Stopped { scanned: 7 });
}
