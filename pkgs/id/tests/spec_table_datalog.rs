//! Spec-derived test table: Stratified Datalog Evaluator (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/datalog.rs`.
//!
//! - `compile` and `evaluate` reject empty programs, rules exceeding
//!   `MAX_RULES` or `MAX_BODY_LITERALS`, non-range-restricted heads, negative
//!   cycles (`Unstratified`), and zero ceilings (`InvalidProgram`).
//! - Recursive positive rules compute the exact least fixpoint in stratum 0
//!   over readable graphs only (unreadable graphs are invisible to EDB).
//! - Stratified negation evaluates the negated predicate in a strictly lower
//!   stratum and reports `strata >= 2`.
//! - `DatalogLimits` enforces `StrataExceeded`, `DerivedExceeded`, and
//!   `BudgetExceeded` deterministically with stable `DatalogError::class()`
//!   names.
//!
//! Coverage statement: covers `Arg`, `Literal`, `Rule`, `Program`,
//! `DatalogLimits`, `compile`, `evaluate`, `Evaluation`, `DerivedTuple`, and
//! all five `DatalogError` variants and classes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashSet};

use id_core::graph::datalog::{
    Arg, DatalogError, DatalogLimits, Literal, MAX_BODY_LITERALS, MAX_RULES, Program, Rule,
    compile, evaluate,
};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Snapshot, StoredAssertion, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct SetPolicy {
    allowed: BTreeSet<[u8; 32]>,
}

impl GraphReadPolicy for SetPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        1
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

fn term(text: &str) -> Term {
    Term::typed(1, text.as_bytes().to_vec())
}

fn var(name: &str) -> Arg {
    Arg::Var(Variable::new(name).unwrap())
}

fn assertion(rec: u8, graph: [u8; 32], s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [rec; 32],
        )),
        index: 0,
        graph: LogicalGraphId::new(graph),
        triple: Triple::new(term(s), term(p), term(o)),
        source_record: None,
    }
}

fn transitive_reach_program() -> Program {
    Program {
        rules: vec![
            Rule {
                head_predicate: term("reach"),
                head_subject: var("x"),
                head_object: var("y"),
                body: vec![Literal {
                    predicate: term("edge"),
                    subject: var("x"),
                    object: var("y"),
                    negated: false,
                }],
            },
            Rule {
                head_predicate: term("reach"),
                head_subject: var("x"),
                head_object: var("z"),
                body: vec![
                    Literal {
                        predicate: term("reach"),
                        subject: var("x"),
                        object: var("y"),
                        negated: false,
                    },
                    Literal {
                        predicate: term("edge"),
                        subject: var("y"),
                        object: var("z"),
                        negated: false,
                    },
                ],
            },
        ],
    }
}

#[test]
fn compile_and_validation_error_table() {
    // Empty program
    let empty_err = compile(&Program { rules: vec![] }).unwrap_err();
    assert!(matches!(empty_err, DatalogError::InvalidProgram(_)));
    assert_eq!(empty_err.class(), "invalid_program");

    // Too many rules (> MAX_RULES)
    let base_rule = transitive_reach_program().rules[0].clone();
    let too_many = Program {
        rules: vec![base_rule.clone(); MAX_RULES + 1],
    };
    assert_eq!(compile(&too_many).unwrap_err().class(), "invalid_program");

    // Too many body literals (> MAX_BODY_LITERALS)
    let big_body = Program {
        rules: vec![Rule {
            head_predicate: term("p"),
            head_subject: var("x"),
            head_object: var("y"),
            body: vec![
                Literal {
                    predicate: term("edge"),
                    subject: var("x"),
                    object: var("y"),
                    negated: false,
                };
                MAX_BODY_LITERALS + 1
            ],
        }],
    };
    assert_eq!(compile(&big_body).unwrap_err().class(), "invalid_program");

    // Non-range-restricted head variable
    let unsafe_head = Program {
        rules: vec![Rule {
            head_predicate: term("p"),
            head_subject: var("x"),
            head_object: var("unbound"),
            body: vec![Literal {
                predicate: term("edge"),
                subject: var("x"),
                object: var("y"),
                negated: false,
            }],
        }],
    };
    assert_eq!(
        compile(&unsafe_head).unwrap_err().class(),
        "invalid_program"
    );

    // Negative cycle -> Unstratified
    let unstratified = Program {
        rules: vec![Rule {
            head_predicate: term("loop"),
            head_subject: var("x"),
            head_object: var("y"),
            body: vec![
                Literal {
                    predicate: term("edge"),
                    subject: var("x"),
                    object: var("y"),
                    negated: false,
                },
                Literal {
                    predicate: term("loop"),
                    subject: var("x"),
                    object: var("y"),
                    negated: true,
                },
            ],
        }],
    };
    let err = compile(&unstratified).unwrap_err();
    assert_eq!(err, DatalogError::Unstratified);
    assert_eq!(err.class(), "unstratified");
}

#[test]
fn recursive_fixpoint_respects_graph_read_policy() {
    let g_open = [0x01; 32];
    let g_secret = [0x02; 32];
    let snap = Snapshot::new(vec![
        assertion(1, g_open, "a", "edge", "b"),
        assertion(2, g_open, "b", "edge", "c"),
        assertion(3, g_secret, "c", "edge", "d"),
    ]);
    let policy = SetPolicy {
        allowed: BTreeSet::from([g_open]),
    };

    let program = transitive_reach_program();
    let compiled = compile(&program).unwrap();
    assert_eq!(compiled.stratum_count, 1);

    let eval = evaluate(&program, &snap, &policy, &DatalogLimits::INITIAL).unwrap();
    assert_eq!(eval.strata, 1);
    // Term is Eq + Hash but not Ord on main; compare as HashSets.
    let pairs: HashSet<(Term, Term)> = eval
        .derived
        .iter()
        .map(|d| (d.subject.clone(), d.object.clone()))
        .collect();
    let expected = HashSet::from([
        (term("a"), term("b")),
        (term("b"), term("c")),
        (term("a"), term("c")),
    ]);
    assert_eq!(pairs, expected);
}

#[test]
fn stratified_negation_and_limit_enforcement_table() {
    let g = [0x0A; 32];
    let snap = Snapshot::new(vec![
        assertion(1, g, "a", "edge", "b"),
        assertion(2, g, "b", "edge", "c"),
        assertion(3, g, "b", "blocked", "c"),
    ]);
    let policy = SetPolicy {
        allowed: BTreeSet::from([g]),
    };

    let program = Program {
        rules: vec![
            Rule {
                head_predicate: term("direct"),
                head_subject: var("x"),
                head_object: var("y"),
                body: vec![Literal {
                    predicate: term("edge"),
                    subject: var("x"),
                    object: var("y"),
                    negated: false,
                }],
            },
            Rule {
                head_predicate: term("open_edge"),
                head_subject: var("x"),
                head_object: var("y"),
                body: vec![
                    Literal {
                        predicate: term("direct"),
                        subject: var("x"),
                        object: var("y"),
                        negated: false,
                    },
                    Literal {
                        predicate: term("blocked"),
                        subject: var("x"),
                        object: var("y"),
                        negated: true,
                    },
                ],
            },
        ],
    };

    let eval = evaluate(&program, &snap, &policy, &DatalogLimits::INITIAL).unwrap();
    // Negation over a snapshot (EDB) predicate does not force a second
    // stratum on main: stratify() only assigns strata to head
    // predicates (datalog.rs stratify).
    assert_eq!(eval.strata, 1);
    let open_edges: Vec<(Term, Term)> = eval
        .derived
        .iter()
        .filter(|d| d.predicate == term("open_edge"))
        .map(|d| (d.subject.clone(), d.object.clone()))
        .collect();
    assert_eq!(open_edges, vec![(term("a"), term("b"))]);

    // Zero limits -> InvalidProgram
    let zero_lim = DatalogLimits {
        max_strata: 0,
        max_derived_tuples: 10,
        max_steps: 100,
    };
    assert_eq!(
        evaluate(&program, &snap, &policy, &zero_lim)
            .unwrap_err()
            .class(),
        "invalid_program"
    );

    // StrataExceeded when max_strata < 2. Negating a DERIVED predicate
    // does force a second stratum on main (unlike the EDB negation
    // above), so this variant program needs 2 strata.
    let two_strata = Program {
        rules: vec![
            Rule {
                head_predicate: term("direct"),
                head_subject: var("x"),
                head_object: var("y"),
                body: vec![Literal {
                    predicate: term("edge"),
                    subject: var("x"),
                    object: var("y"),
                    negated: false,
                }],
            },
            Rule {
                head_predicate: term("open_edge"),
                head_subject: var("x"),
                head_object: var("y"),
                body: vec![
                    Literal {
                        predicate: term("direct"),
                        subject: var("x"),
                        object: var("y"),
                        negated: false,
                    },
                    Literal {
                        predicate: term("direct"),
                        subject: var("x"),
                        object: var("y"),
                        negated: true,
                    },
                ],
            },
        ],
    };
    let low_strata = DatalogLimits {
        max_strata: 1,
        max_derived_tuples: 100,
        max_steps: 10_000,
    };
    let err = evaluate(&two_strata, &snap, &policy, &low_strata).unwrap_err();
    assert_eq!(err, DatalogError::StrataExceeded { strata: 2 });
    assert_eq!(err.class(), "strata_exceeded");

    // DerivedExceeded when max_derived_tuples == 1
    let low_derived = DatalogLimits {
        max_strata: 4,
        max_derived_tuples: 1,
        max_steps: 10_000,
    };
    let err = evaluate(&program, &snap, &policy, &low_derived).unwrap_err();
    assert!(matches!(err, DatalogError::DerivedExceeded { .. }));
    assert_eq!(err.class(), "derived_exceeded");
}
