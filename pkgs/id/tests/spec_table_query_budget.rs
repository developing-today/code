//! Spec-derived table-driven integration tests for `id_core::graph::query_budget`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern,
    TriplePattern,
};
use id_core::graph::query_budget::{
    BudgetDimension, BudgetExhaustion, BudgetedError, BudgetedSession, ExhaustionJournal,
    QueryBudget,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct ReadAll;

impl GraphReadPolicy for ReadAll {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        true
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }
}

fn term(text: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: text.as_bytes().to_vec(),
    }
}

fn sample_snapshot() -> Snapshot {
    let graph = LogicalGraphId::new([7; 32]);
    Snapshot::new(
        (0..16_u32)
            .map(|i| StoredAssertion {
                record: EnvelopeId::from_content_id(
                    ContentId::of_bytes(HashProfile::RawBlake3_256, &i.to_le_bytes()).unwrap(),
                ),
                index: 0,
                graph,
                triple: Triple {
                    subject: term("s1"),
                    predicate: term("p"),
                    object: term(&format!("o{i}")),
                },
                source_record: None,
            })
            .collect(),
    )
}

fn sample_query(limit: Option<u32>) -> Query {
    Query {
        patterns: vec![TriplePattern {
            subject: Some(TermPattern::Exact(term("s1"))),
            ..TriplePattern::default()
        }],
        projection: Vec::new(),
        limit,
        cursor: None,
    }
}

#[test]
fn query_budget_validity_and_dimension_names_table() {
    let budget_cases: &[(QueryBudget, bool)] = &[
        (
            QueryBudget {
                max_scanned: 100,
                max_rows: 10,
                max_pages: 2,
                max_elapsed_ms: 500,
            },
            true,
        ),
        (
            QueryBudget {
                max_scanned: 0,
                max_rows: 10,
                max_pages: 2,
                max_elapsed_ms: 500,
            },
            false,
        ),
        (
            QueryBudget {
                max_scanned: 100,
                max_rows: 0,
                max_pages: 2,
                max_elapsed_ms: 500,
            },
            false,
        ),
        (
            QueryBudget {
                max_scanned: 100,
                max_rows: 10,
                max_pages: 0,
                max_elapsed_ms: 500,
            },
            false,
        ),
        (
            QueryBudget {
                max_scanned: 100,
                max_rows: 10,
                max_pages: 2,
                max_elapsed_ms: 0,
            },
            false,
        ),
    ];

    for &(budget, expected) in budget_cases {
        assert_eq!(budget.is_valid(), expected);
    }

    let dim_cases: &[(BudgetDimension, &str)] = &[
        (BudgetDimension::Scanned, "scanned"),
        (BudgetDimension::Rows, "rows"),
        (BudgetDimension::Pages, "pages"),
        (BudgetDimension::Elapsed, "elapsed"),
    ];
    for &(dim, expected_name) in dim_cases {
        assert_eq!(dim.name(), expected_name);
    }
}

#[test]
fn budget_exhaustion_canonical_bytes_and_digest_determinism() {
    let base = BudgetExhaustion {
        seq: 0,
        prev: [0; 32],
        capability: [1; 32],
        query: [2; 32],
        dimension: BudgetDimension::Pages,
        limit: 1,
        used: 1,
        at_ms: 1_000,
    };
    assert_eq!(base.canonical_bytes(), base.canonical_bytes());
    assert_eq!(base.digest(), base.digest());

    let mut changed_dim = base;
    changed_dim.dimension = BudgetDimension::Rows;
    assert_ne!(base.digest(), changed_dim.digest());

    let mut changed_seq = base;
    changed_seq.seq = 1;
    assert_ne!(base.digest(), changed_seq.digest());
}

#[test]
fn budgeted_session_invalid_pages_and_elapsed_exhaustion_chain() {
    let snap = sample_snapshot();
    let q = sample_query(Some(2));
    let policy = ReadAll;
    let profile = Profile::default();
    let mut journal = ExhaustionJournal::new();
    assert_eq!(journal.appended(), 0);
    assert_eq!(journal.head(), [0; 32]);
    assert!(journal.verify_chain());

    // Invalid budget refuses without appending to the journal.
    let mut bad_session = BudgetedSession::new(
        [9; 32],
        QueryBudget {
            max_scanned: 0,
            max_rows: 10,
            max_pages: 1,
            max_elapsed_ms: 100,
        },
    );
    let mut now = 1_000_u64;
    let err = bad_session
        .run_page(&q, &snap, &policy, &profile, &mut || now, &mut journal)
        .unwrap_err();
    assert_eq!(err, BudgetedError::InvalidBudget);
    assert_eq!(journal.appended(), 0);

    // Pages budget: 1 page succeeds, 2nd page exhausts Pages and journals record 0.
    let mut page_session = BudgetedSession::new(
        [1; 32],
        QueryBudget {
            max_scanned: 10_000,
            max_rows: 100,
            max_pages: 1,
            max_elapsed_ms: 5_000,
        },
    );
    let page = page_session
        .run_page(&q, &snap, &policy, &profile, &mut || now, &mut journal)
        .unwrap();
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page_session.used().2, 1);
    assert!(page_session.exhausted().is_none());

    now += 10;
    let first_exhaust = page_session
        .run_page(&q, &snap, &policy, &profile, &mut || now, &mut journal)
        .unwrap_err();
    let rec0 = match first_exhaust {
        BudgetedError::Exhausted(rec) => *rec,
        other => panic!("expected Exhausted(Pages), got {other:?}"),
    };
    assert_eq!(rec0.seq, 0);
    assert_eq!(rec0.prev, [0; 32]);
    assert_eq!(rec0.dimension, BudgetDimension::Pages);
    assert_eq!(journal.appended(), 1);
    assert_eq!(journal.head(), rec0.digest());
    assert!(journal.verify_chain());

    // Re-calling an already-exhausted session returns the cached record without re-appending.
    let repeat = page_session
        .run_page(&q, &snap, &policy, &profile, &mut || now, &mut journal)
        .unwrap_err();
    assert_eq!(repeat, BudgetedError::Exhausted(Box::new(rec0)));
    assert_eq!(journal.appended(), 1);

    // Second session exhausting Elapsed chains onto rec0.digest().
    let mut elapsed_session = BudgetedSession::new(
        [2; 32],
        QueryBudget {
            max_scanned: 10_000,
            max_rows: 100,
            max_pages: 10,
            max_elapsed_ms: 50,
        },
    );
    let mut ticks = [2_000_u64, 2_100_u64].into_iter();
    let elapsed_err = elapsed_session
        .run_page(
            &q,
            &snap,
            &policy,
            &profile,
            &mut || ticks.next().unwrap_or(2_100),
            &mut journal,
        )
        .unwrap_err();
    let rec1 = match elapsed_err {
        BudgetedError::Exhausted(rec) => *rec,
        other => panic!("expected Exhausted(Elapsed), got {other:?}"),
    };
    assert_eq!(rec1.seq, 1);
    assert_eq!(rec1.prev, rec0.digest());
    assert_eq!(rec1.dimension, BudgetDimension::Elapsed);
    assert_eq!(journal.appended(), 2);
    assert_eq!(journal.head(), rec1.digest());
    assert!(journal.verify_chain());
}
