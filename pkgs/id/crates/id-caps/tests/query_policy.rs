//! Oracle: #5817's grant AND clearance truth table, S2 default and remote
//! S3 prohibition. Paired-world properties compare all evaluator observables.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_caps::query_policy::{ClassifiedGraphPolicy, QueryOrigin, QuerySensitivity};
use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern,
    Variable, run,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

const LEVELS: [QuerySensitivity; 4] = [
    QuerySensitivity::S0,
    QuerySensitivity::S1,
    QuerySensitivity::S2,
    QuerySensitivity::S3,
];

struct Authority {
    allow: bool,
    generation: u64,
}
impl GraphReadPolicy for Authority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow
    }
    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}
fn fact(g: u8, id: u8, subject: u8, object: u8) -> StoredAssertion {
    StoredAssertion {
        graph: graph(g),
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [id; 32])),
        index: 0,
        triple: Triple::new(term(subject), term(42), term(object)),
        source_record: None,
    }
}
fn term(n: u8) -> Term {
    Term::typed(1, vec![n])
}
fn query() -> Query {
    Query {
        patterns: vec![TriplePattern::default()],
        projection: vec![],
        limit: Some(1),
        cursor: None,
    }
}

#[test]
fn test_classification_grant_clearance_origin_matrix() {
    // Oracle: integer rank table, independently of the enum's ordering.
    let snapshot = Snapshot::new(vec![fact(1, 1, 1, 2)]);
    for (classification_rank, classification) in LEVELS.into_iter().enumerate() {
        for (clearance_rank, clearance) in LEVELS.into_iter().enumerate() {
            for origin in [QueryOrigin::Local, QueryOrigin::Remote] {
                for allow in [false, true] {
                    let authority = Authority {
                        allow,
                        generation: 0,
                    };
                    let classifications = HashMap::from([(graph(1), classification)]);
                    let policy = ClassifiedGraphPolicy {
                        authority: &authority,
                        classifications: &classifications,
                        clearance,
                        origin,
                    };
                    let expected = allow
                        && classification_rank <= clearance_rank
                        && !(classification_rank == 3 && origin == QueryOrigin::Remote);
                    assert_eq!(
                        policy.may_read(&graph(1)),
                        expected,
                        "class={classification_rank} clearance={clearance_rank} origin={origin:?} grant={allow}"
                    );
                    let page = run(&query(), &snapshot, &policy, &Profile::INITIAL).unwrap();
                    assert_eq!(page.rows.len(), usize::from(expected));
                    assert_eq!(page.cost.scanned, u64::from(expected));
                }
            }
        }
    }
    // Oracle: unclassified means S2, not S0 or S3.
    let authority = Authority {
        allow: true,
        generation: 0,
    };
    let classifications = HashMap::new();
    for (rank, clearance) in LEVELS.into_iter().enumerate() {
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance,
            origin: QueryOrigin::Remote,
        };
        assert_eq!(policy.may_read(&graph(1)), rank >= 2);
    }
}

#[test]
fn test_cursor_binds_clearance_origin_authority_and_effective_scope() {
    // Oracle: an unchanged policy resumes, changed authority refuses.
    let snapshot = Snapshot::new(vec![fact(1, 1, 1, 2), fact(1, 2, 2, 3)]);
    let authority = Authority {
        allow: true,
        generation: 7,
    };
    let mut classifications = HashMap::from([(graph(1), QuerySensitivity::S0)]);
    let policy = ClassifiedGraphPolicy {
        authority: &authority,
        classifications: &classifications,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    let mut q = query();
    q.cursor = run(&q, &snapshot, &policy, &Profile::INITIAL)
        .unwrap()
        .next_cursor;
    assert!(q.cursor.is_some());
    assert_eq!(
        run(&q, &snapshot, &policy, &Profile::INITIAL)
            .unwrap()
            .rows
            .len(),
        1
    );
    let other_authority = Authority {
        allow: true,
        generation: 8,
    };
    for changed in [
        ClassifiedGraphPolicy {
            clearance: QuerySensitivity::S3,
            ..policy
        },
        ClassifiedGraphPolicy {
            origin: QueryOrigin::Remote,
            ..policy
        },
        ClassifiedGraphPolicy {
            authority: &other_authority,
            ..policy
        },
    ] {
        assert!(run(&q, &snapshot, &changed, &Profile::INITIAL).is_err());
    }
    classifications.insert(graph(1), QuerySensitivity::S3);
    let changed = ClassifiedGraphPolicy {
        authority: &authority,
        classifications: &classifications,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    assert!(run(&q, &snapshot, &changed, &Profile::INITIAL).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn test_hidden_graph_non_interference(hidden in prop::collection::vec((0_u8..100, 0_u8..100), 0..40)) {
        // Oracle: worlds differing only in remote-S3 facts have identical
        // rows, step cost, frontiers, cursor bytes and resumed pages.
        let authority = Authority { allow: true, generation: 0 };
        let classifications = HashMap::from([
            (graph(1), QuerySensitivity::S0), (graph(2), QuerySensitivity::S3),
        ]);
        let policy = ClassifiedGraphPolicy {
            authority: &authority, classifications: &classifications,
            clearance: QuerySensitivity::S3, origin: QueryOrigin::Remote,
        };
        let visible = vec![fact(1, 1, 1, 2), fact(1, 2, 2, 3), fact(1, 3, 3, 4)];
        let baseline = Snapshot::new(visible.clone());
        let mut facts = visible;
        for (index, (s, o)) in hidden.into_iter().enumerate() {
            facts.push(fact(2, 100 + index as u8, s, o));
        }
        let expanded = Snapshot::new(facts);
        let mut q = query();
        loop {
            let left = run(&q, &baseline, &policy, &Profile::INITIAL).unwrap();
            let right = run(&q, &expanded, &policy, &Profile::INITIAL).unwrap();
            prop_assert_eq!(&left, &right);
            q.cursor = left.next_cursor;
            if q.cursor.is_none() { break; }
        }
        // Explicit hidden graphs are as absent graphs, not an error signal.
        q.patterns[0].graph = Some(graph(2));
        prop_assert_eq!(run(&q, &baseline, &policy, &Profile::INITIAL),
                        run(&q, &expanded, &policy, &Profile::INITIAL));
        // A two-pattern join cannot reach a restricted intermediate graph.
        let join = Variable::new("join").unwrap();
        q.patterns = vec![
            TriplePattern { graph: Some(graph(1)), object: Some(TermPattern::Var(join.clone())), ..TriplePattern::default() },
            TriplePattern { graph: Some(graph(2)), subject: Some(TermPattern::Var(join)), ..TriplePattern::default() },
        ];
        let left = run(&q, &baseline, &policy, &Profile::INITIAL).unwrap();
        let right = run(&q, &expanded, &policy, &Profile::INITIAL).unwrap();
        prop_assert!(left.rows.is_empty());
        prop_assert_eq!(left, right);
    }
}

#[test]
fn test_generation_advances_on_reclassification() {
    // Oracle: classifications are an authority input, so changing one
    // advances the generation even when clearance/origin/inner authority
    // and the readable set are unchanged; identical maps agree regardless
    // of insertion order.
    let authority = Authority {
        allow: true,
        generation: 7,
    };
    let generation = |classifications: &HashMap<LogicalGraphId, QuerySensitivity>| {
        ClassifiedGraphPolicy {
            authority: &authority,
            classifications,
            clearance: QuerySensitivity::S3,
            origin: QueryOrigin::Local,
        }
        .authority_generation()
    };
    let before = HashMap::from([
        (graph(1), QuerySensitivity::S0),
        (graph(2), QuerySensitivity::S1),
    ]);
    let reordered = HashMap::from([
        (graph(2), QuerySensitivity::S1),
        (graph(1), QuerySensitivity::S0),
    ]);
    assert_eq!(generation(&before), generation(&reordered));
    let reclassified = HashMap::from([
        (graph(1), QuerySensitivity::S3),
        (graph(2), QuerySensitivity::S1),
    ]);
    assert_ne!(generation(&before), generation(&reclassified));
    let added = HashMap::from([
        (graph(1), QuerySensitivity::S0),
        (graph(2), QuerySensitivity::S1),
        (graph(3), QuerySensitivity::S2),
    ]);
    assert_ne!(generation(&before), generation(&added));
    assert_ne!(generation(&before), generation(&HashMap::new()));
}
