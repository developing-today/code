//! Bounded stratified Datalog over a graph snapshot (#21524).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::datalog::{
    Arg, DatalogError, DatalogLimits, DerivedTuple, Evaluation, Literal, Program, Rule, evaluate,
};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Snapshot, StoredAssertion, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct Reads(BTreeSet<u8>);
impl GraphReadPolicy for Reads {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.0.contains(&graph.as_bytes()[0])
    }
    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

const fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn t(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

fn v(name: &str) -> Arg {
    Arg::Var(Variable::new(name).unwrap())
}

fn c(s: &str) -> Arg {
    Arg::Const(t(s))
}

fn lit(pred: &str, subject: Arg, object: Arg, negated: bool) -> Literal {
    Literal {
        predicate: t(pred),
        subject,
        object,
        negated,
    }
}

fn pos(pred: &str, subject: Arg, object: Arg) -> Literal {
    lit(pred, subject, object, false)
}

fn edge(g: u8, n: u32, s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(
                HashProfile::RawBlake3_256,
                &[&[g][..], &n.to_be_bytes()].concat(),
            )
            .unwrap(),
        ),
        index: 0,
        graph: graph(g),
        triple: Triple {
            subject: t(s),
            predicate: t(p),
            object: t(o),
        },
        source_record: None,
    }
}

fn pairs(found: &Evaluation, pred: &str) -> Vec<(String, String, u32)> {
    let text = |term: &Term| match term {
        Term::Typed { bytes, .. } => String::from_utf8(bytes.clone()).unwrap(),
        other => panic!("unexpected term {other:?}"),
    };
    found
        .derived
        .iter()
        .filter(|d| text(&d.predicate) == pred)
        .map(|d| (text(&d.subject), text(&d.object), d.stratum))
        .collect()
}

/// parent: a->b, b->c, c->d. blocked: c->c.
fn family() -> Vec<StoredAssertion> {
    vec![
        edge(1, 1, "a", "parent", "b"),
        edge(1, 2, "b", "parent", "c"),
        edge(1, 3, "c", "parent", "d"),
        edge(1, 4, "c", "blocked", "c"),
    ]
}

fn ancestor_program() -> Program {
    Program {
        rules: vec![
            Rule {
                head_predicate: t("ancestor"),
                head_subject: v("X"),
                head_object: v("Y"),
                body: vec![pos("parent", v("X"), v("Y"))],
            },
            Rule {
                head_predicate: t("ancestor"),
                head_subject: v("X"),
                head_object: v("Y"),
                body: vec![
                    pos("parent", v("X"), v("Z")),
                    pos("ancestor", v("Z"), v("Y")),
                ],
            },
        ],
    }
}

#[test]
fn recursive_rules_close_over_the_base_relation() {
    let found = evaluate(
        &ancestor_program(),
        &Snapshot::new(family()),
        &Reads(BTreeSet::from([1])),
        &DatalogLimits::INITIAL,
    )
    .unwrap();
    assert_eq!(
        pairs(&found, "ancestor"),
        [
            ("a".into(), "b".into(), 0),
            ("a".into(), "c".into(), 0),
            ("a".into(), "d".into(), 0),
            ("b".into(), "c".into(), 0),
            ("b".into(), "d".into(), 0),
            ("c".into(), "d".into(), 0),
        ]
    );
    assert_eq!(found.strata, 1);
    assert_eq!(found.cost.returned, 6);
}

#[test]
fn negation_reads_the_completed_lower_stratum() {
    let mut program = ancestor_program();
    program.rules.push(Rule {
        head_predicate: t("blocked_ancestor"),
        head_subject: v("X"),
        head_object: v("Y"),
        body: vec![
            pos("ancestor", v("X"), v("Y")),
            pos("blocked", v("Y"), v("Y")),
        ],
    });
    program.rules.push(Rule {
        head_predicate: t("unblocked_descendant"),
        head_subject: v("X"),
        head_object: v("Y"),
        body: vec![
            pos("ancestor", v("X"), v("Y")),
            lit("blocked_ancestor", v("X"), v("Y"), true),
        ],
    });
    let found = evaluate(
        &program,
        &Snapshot::new(family()),
        &Reads(BTreeSet::from([1])),
        &DatalogLimits::INITIAL,
    )
    .unwrap();
    // c is blocked (c blocked c); a, b and d are not.
    assert_eq!(
        pairs(&found, "unblocked_descendant"),
        [
            ("a".into(), "b".into(), 1),
            ("a".into(), "d".into(), 1),
            ("b".into(), "d".into(), 1),
            ("c".into(), "d".into(), 1),
        ]
    );
    assert_eq!(found.strata, 2);
    // The ancestor relation itself is unchanged and one stratum lower.
    assert_eq!(pairs(&found, "ancestor").len(), 6);
    assert!(pairs(&found, "ancestor").iter().all(|p| p.2 == 0));
}

#[test]
fn negation_inside_a_cycle_is_unstratified() {
    let program = Program {
        rules: vec![
            Rule {
                head_predicate: t("p"),
                head_subject: v("X"),
                head_object: v("Y"),
                body: vec![
                    pos("parent", v("X"), v("Y")),
                    lit("q", v("X"), v("Y"), true),
                ],
            },
            Rule {
                head_predicate: t("q"),
                head_subject: v("X"),
                head_object: v("Y"),
                body: vec![
                    pos("parent", v("X"), v("Y")),
                    lit("p", v("X"), v("Y"), true),
                ],
            },
        ],
    };
    let err = evaluate(
        &program,
        &Snapshot::new(family()),
        &Reads(BTreeSet::from([1])),
        &DatalogLimits::INITIAL,
    )
    .unwrap_err();
    assert_eq!(err, DatalogError::Unstratified);
    assert_eq!(err.class(), "unstratified");
}

#[test]
fn unreadable_graphs_contribute_no_base_tuples() {
    let mut assertions = family();
    assertions.push(edge(2, 9, "d", "parent", "x"));
    assertions.push(edge(2, 10, "x", "parent", "y"));
    let visible = evaluate(
        &ancestor_program(),
        &Snapshot::new(assertions.clone()),
        &Reads(BTreeSet::from([1])),
        &DatalogLimits::INITIAL,
    )
    .unwrap();
    assert_eq!(pairs(&visible, "ancestor").len(), 6);
    let both = evaluate(
        &ancestor_program(),
        &Snapshot::new(assertions),
        &Reads(BTreeSet::from([1, 2])),
        &DatalogLimits::INITIAL,
    )
    .unwrap();
    assert!(pairs(&both, "ancestor").len() > 6);
    assert_ne!(visible, both);
}

#[test]
fn ceilings_and_range_restriction_refuse_instead_of_truncating() {
    let snapshot = Snapshot::new(family());
    let policy = Reads(BTreeSet::from([1]));

    let tight = DatalogLimits {
        max_strata: 16,
        max_derived_tuples: 3,
        max_steps: 1_000_000,
    };
    assert_eq!(
        evaluate(&ancestor_program(), &snapshot, &policy, &tight),
        Err(DatalogError::DerivedExceeded { derived: 4 })
    );

    let starved = DatalogLimits {
        max_strata: 16,
        max_derived_tuples: 10_000,
        max_steps: 2,
    };
    match evaluate(&ancestor_program(), &snapshot, &policy, &starved) {
        Err(DatalogError::BudgetExceeded { .. }) => {}
        other => panic!("expected budget exceeded, got {other:?}"),
    }

    // A head variable no positive literal binds.
    let bad = Program {
        rules: vec![Rule {
            head_predicate: t("p"),
            head_subject: v("X"),
            head_object: v("FREE"),
            body: vec![pos("parent", v("X"), v("Y"))],
        }],
    };
    assert_eq!(
        evaluate(&bad, &snapshot, &policy, &DatalogLimits::INITIAL)
            .unwrap_err()
            .class(),
        "invalid_program"
    );

    // Constant arguments filter the base relation.
    let rooted = Program {
        rules: vec![Rule {
            head_predicate: t("child_of_a"),
            head_subject: c("a"),
            head_object: v("Y"),
            body: vec![pos("parent", c("a"), v("Y"))],
        }],
    };
    let found = evaluate(&rooted, &snapshot, &policy, &DatalogLimits::INITIAL).unwrap();
    assert_eq!(
        found.derived,
        [DerivedTuple {
            predicate: t("child_of_a"),
            subject: t("a"),
            object: t("b"),
            stratum: 0,
        }]
    );
}
