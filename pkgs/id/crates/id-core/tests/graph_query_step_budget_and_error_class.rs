#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable, run,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct AllowAll;
impl GraphReadPolicy for AllowAll {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        true
    }
}

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

#[test]
fn step_budget_enforced_and_first_page_stops_early_on_hot_subject() {
    let g = LogicalGraphId::new([9; 32]);
    let assertions: Vec<StoredAssertion> = (0..50_u32)
        .map(|i| StoredAssertion {
            record: EnvelopeId::from_content_id(
                ContentId::of_bytes(HashProfile::RawBlake3_256, &i.to_be_bytes()).unwrap(),
            ),
            index: i,
            graph: g,
            triple: Triple {
                subject: term("hot"),
                predicate: term("edge"),
                object: term(&format!("n{i:03}")),
            },
            source_record: None,
        })
        .collect();
    let snap = Snapshot::new(assertions);

    let o = Variable::new("o").unwrap();
    let query = Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: Some(TermPattern::Exact(term("hot"))),
            predicate: None,
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![o],
        limit: Some(3),
        cursor: None,
    };

    // Early stop scans limit + 1 = 4 candidates instead of all 50.
    let page = run(&query, &snap, &AllowAll, &Profile::INITIAL).unwrap();
    assert_eq!(page.rows.len(), 3);
    assert_eq!(page.cost.returned, 3);
    assert_eq!(page.cost.scanned, 4);
    assert!(!page.complete);

    // Budget of 2 steps triggers BudgetExceeded { scanned: 3 }.
    let tight = Profile {
        page_default: 3,
        row_ceiling: 10,
        max_steps: 2,
    };
    assert_eq!(
        run(&query, &snap, &AllowAll, &tight),
        Err(QueryError::BudgetExceeded { scanned: 3 })
    );

    assert_eq!(QueryError::InvalidPattern("x").class(), "invalid_pattern");
    assert_eq!(QueryError::UnauthorizedGraph.class(), "unauthorized_graph");
    assert_eq!(QueryError::CursorExpired.class(), "cursor_expired");
    assert_eq!(QueryError::CursorMismatch.class(), "cursor_mismatch");
    assert_eq!(
        QueryError::BudgetExceeded { scanned: 3 }.class(),
        "budget_exceeded"
    );
}
