//! Integration tests pinning `ViewError::NotOnePattern` and
//! `ViewError::PositionNotShown` in `id_core::graph::view::GraphView::build`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::graph::term::Term;
use id_core::graph::view::{GraphView, ViewError};

fn exact(s: &str) -> TermPattern {
    TermPattern::Exact(Term::typed(1, s.as_bytes().to_vec()))
}

#[test]
fn zero_or_two_patterns_and_hidden_positions_are_rejected() {
    let empty_q = Query {
        patterns: vec![],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert_eq!(
        GraphView::build(&empty_q, &[], None),
        Err(ViewError::NotOnePattern)
    );

    let pat = TriplePattern {
        graph: None,
        subject: Some(exact("s")),
        predicate: Some(exact("p")),
        object: Some(exact("o")),
    };
    let two_q = Query {
        patterns: vec![pat.clone(), pat],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert_eq!(
        GraphView::build(&two_q, &[], None),
        Err(ViewError::NotOnePattern)
    );

    let no_subj = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: None,
            predicate: Some(exact("p")),
            object: Some(exact("o")),
        }],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert_eq!(
        GraphView::build(&no_subj, &[], None),
        Err(ViewError::PositionNotShown("subject"))
    );

    let unprojected = Variable::new("p").unwrap();
    let hidden_pred = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(exact("s")),
            predicate: Some(TermPattern::Var(unprojected)),
            object: Some(exact("o")),
        }],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert_eq!(
        GraphView::build(&hidden_pred, &[], None),
        Err(ViewError::PositionNotShown("predicate"))
    );

    let no_obj = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(exact("s")),
            predicate: Some(exact("p")),
            object: None,
        }],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert_eq!(
        GraphView::build(&no_obj, &[], None),
        Err(ViewError::PositionNotShown("object"))
    );
}
