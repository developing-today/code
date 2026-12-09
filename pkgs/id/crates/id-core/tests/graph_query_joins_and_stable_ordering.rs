#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern,
    Variable, run,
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

fn env_id(seed: &[u8]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::of_bytes(HashProfile::RawBlake3_256, seed).unwrap())
}

#[test]
fn two_hop_join_reports_provenance_and_order_independent_of_snapshot_input() {
    let g = LogicalGraphId::new([3; 32]);
    let ev1 = env_id(b"r1");
    let ev2 = env_id(b"r2");
    let ev3 = env_id(b"r3");
    let src = env_id(b"evidence");

    let assertions = vec![
        StoredAssertion {
            record: ev1,
            index: 0,
            graph: g,
            triple: Triple {
                subject: term("alice"),
                predicate: term("follows"),
                object: term("bob"),
            },
            source_record: Some(src),
        },
        StoredAssertion {
            record: ev2,
            index: 0,
            graph: g,
            triple: Triple {
                subject: term("bob"),
                predicate: term("name"),
                object: term("Robert"),
            },
            source_record: None,
        },
        StoredAssertion {
            record: ev3,
            index: 0,
            graph: g,
            triple: Triple {
                subject: term("alice"),
                predicate: term("follows"),
                object: term("carol"),
            },
            source_record: None,
        },
        StoredAssertion {
            record: ev3,
            index: 1,
            graph: g,
            triple: Triple {
                subject: term("carol"),
                predicate: term("name"),
                object: term("Caroline"),
            },
            source_record: Some(src),
        },
    ];

    let snap_a = Snapshot::new(assertions.clone());
    let mut reversed = assertions;
    reversed.reverse();
    let snap_b = Snapshot::new(reversed);

    let mid = Variable::new("mid").unwrap();
    let label = Variable::new("label").unwrap();
    let query = Query {
        patterns: vec![
            TriplePattern {
                graph: Some(g),
                subject: Some(TermPattern::Exact(term("alice"))),
                predicate: Some(TermPattern::Exact(term("follows"))),
                object: Some(TermPattern::Var(mid.clone())),
            },
            TriplePattern {
                graph: Some(g),
                subject: Some(TermPattern::Var(mid)),
                predicate: Some(TermPattern::Exact(term("name"))),
                object: Some(TermPattern::Var(label.clone())),
            },
        ],
        projection: vec![label],
        limit: Some(10),
        cursor: None,
    };

    let page_a = run(&query, &snap_a, &AllowAll, &Profile::INITIAL).unwrap();
    let page_b = run(&query, &snap_b, &AllowAll, &Profile::INITIAL).unwrap();
    assert_eq!(page_a.rows, page_b.rows);
    assert_eq!(page_a.rows.len(), 2);
    assert!(page_a.complete);
    assert_eq!(page_a.rows[0].values, vec![term("Robert")]);
    assert_eq!(page_a.rows[0].matched[0].source_record, Some(src));
    assert_eq!(page_a.rows[1].values, vec![term("Caroline")]);
    assert_eq!(page_a.rows[1].matched[1].source_record, Some(src));
}
