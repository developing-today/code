#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable, run,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct GenPolicy {
    generation: u64,
}

impl GraphReadPolicy for GenPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        true
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

#[test]
fn cursor_resume_fails_with_cursor_expired_when_authority_generation_advances() {
    let g = LogicalGraphId::new([7; 32]);
    let assertions: Vec<StoredAssertion> = (0..3_u32)
        .map(|i| StoredAssertion {
            record: EnvelopeId::from_content_id(
                ContentId::of_bytes(HashProfile::RawBlake3_256, &i.to_be_bytes()).unwrap(),
            ),
            index: i,
            graph: g,
            triple: Triple {
                subject: term("s"),
                predicate: term("p"),
                object: term(&format!("o{i}")),
            },
            source_record: None,
        })
        .collect();
    let snap = Snapshot::new(assertions);

    let o = Variable::new("o").unwrap();
    let mut query = Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: Some(TermPattern::Exact(term("s"))),
            predicate: None,
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![o],
        limit: Some(1),
        cursor: None,
    };

    let gen1 = GenPolicy { generation: 1 };
    let page1 = run(&query, &snap, &gen1, &Profile::INITIAL).unwrap();
    let cursor = page1.next_cursor.unwrap();
    query.cursor = Some(cursor);

    // Same generation resumes cleanly.
    let page2 = run(&query, &snap, &gen1, &Profile::INITIAL).unwrap();
    assert_eq!(page2.rows.len(), 1);

    // Bumped authority generation rejects cursor as CursorExpired.
    let gen2 = GenPolicy { generation: 2 };
    assert_eq!(
        run(&query, &snap, &gen2, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
}
