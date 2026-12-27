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

fn assertion(g: LogicalGraphId, i: u32) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(HashProfile::RawBlake3_256, &i.to_be_bytes()).unwrap(),
        ),
        index: i,
        graph: g,
        triple: Triple {
            subject: term("hub"),
            predicate: term("item"),
            object: term(&format!("v{i:02}")),
        },
        source_record: None,
    }
}

#[test]
fn cursor_pages_exhaust_all_rows_and_reject_mismatched_query_or_frontier() {
    let g = LogicalGraphId::new([4; 32]);
    let snap = Snapshot::new((0..5).map(|i| assertion(g, i)).collect());
    let o = Variable::new("o").unwrap();

    let mut q = Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: Some(TermPattern::Exact(term("hub"))),
            predicate: None,
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![o],
        limit: Some(2),
        cursor: None,
    };

    let d1 = q.digest();
    let p1 = run(&q, &snap, &AllowAll, &Profile::INITIAL).unwrap();
    assert_eq!(p1.rows.len(), 2);
    assert!(!p1.complete);
    let c1 = p1.next_cursor.clone().unwrap();

    // Digest is independent of limit and cursor.
    q.limit = Some(3);
    q.cursor = Some(c1.clone());
    assert_eq!(q.digest(), d1);

    let p2 = run(&q, &snap, &AllowAll, &Profile::INITIAL).unwrap();
    assert_eq!(p2.rows.len(), 3);
    assert!(p2.complete);
    assert!(p2.next_cursor.is_none());

    // Changing query pattern invalidates cursor -> CursorMismatch.
    let mut other_q = q.clone();
    other_q.patterns[0].predicate = Some(TermPattern::Exact(term("item")));
    assert_eq!(
        run(&other_q, &snap, &AllowAll, &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );

    // Advancing snapshot invalidates cursor -> CursorExpired.
    let snap2 = Snapshot::new((0..6).map(|i| assertion(g, i)).collect());
    assert_eq!(
        run(&q, &snap2, &AllowAll, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
}
