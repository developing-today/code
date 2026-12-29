//! Spec-derived test table for `id_core::graph::query` (#20793, #20785).
//!
//! Covers operator profile defaults, variable name validation, error classes,
//! conjunctive joins, deterministic pagination cursors, disclosure profiles,
//! authority generation binding, step budget enforcement, and triple/scope
//! digest helpers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::CursorError;
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, KEYSET_DISAMBIG_CURSOR_VERSION, MAX_PATTERNS,
    MAX_VARIABLE_BYTES, Profile, Query, QueryError, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable, assertion_triple_digest, canonical_term_bytes, raw_triple_digest, run,
    scope_hash,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct FixedPolicy {
    allowed: Vec<LogicalGraphId>,
    authority_gen: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for FixedPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph)
    }

    fn authority_generation(&self) -> u64 {
        self.authority_gen
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn graph(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn env_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn typed(tag: u64, text: &str) -> Term {
    Term::Typed {
        type_tag: tag,
        bytes: text.as_bytes().to_vec(),
    }
}

fn assertion(
    rec_seed: u8,
    index: u32,
    g: LogicalGraphId,
    s: &str,
    p: &str,
    o: &str,
    src: Option<EnvelopeId>,
) -> StoredAssertion {
    StoredAssertion {
        record: env_id(rec_seed),
        index,
        graph: g,
        triple: Triple {
            subject: typed(1, s),
            predicate: typed(2, p),
            object: typed(1, o),
        },
        source_record: src,
    }
}

#[test]
fn query_constants_and_profile_initial_values() {
    assert_eq!(MAX_PATTERNS, 8);
    assert_eq!(MAX_VARIABLE_BYTES, 64);
    assert_eq!(KEYSET_DISAMBIG_CURSOR_VERSION, 4);
    assert_eq!(
        Profile::INITIAL,
        Profile {
            page_default: 100,
            row_ceiling: 1_000,
            max_steps: 1_000_000,
        }
    );
    assert_eq!(
        DisclosureProfile::default(),
        DisclosureProfile::DiscloseUnauthorized
    );
}

#[test]
fn variable_name_validation_table() {
    let max_ok = "a".repeat(MAX_VARIABLE_BYTES);
    let too_long = "a".repeat(MAX_VARIABLE_BYTES + 1);
    let cases: [(&str, bool); 9] = [
        ("x", true),
        ("node_1", true),
        ("Z9_abc", true),
        (&max_ok, true),
        ("", false),
        (&too_long, false),
        ("a-b", false),
        ("a b", false),
        ("a.b", false),
    ];
    for (name, should_accept) in cases {
        let res = Variable::new(name);
        if should_accept {
            assert_eq!(res.unwrap().name(), name);
        } else {
            let err = res.unwrap_err();
            assert_eq!(err.class(), "invalid_pattern");
            assert!(matches!(err, QueryError::InvalidPattern(_)));
        }
    }
}

#[test]
fn query_error_class_and_cursor_error_conversion_table() {
    let cases: [(QueryError, &str); 5] = [
        (QueryError::InvalidPattern("empty"), "invalid_pattern"),
        (QueryError::UnauthorizedGraph, "unauthorized_graph"),
        (QueryError::CursorExpired, "cursor_expired"),
        (QueryError::CursorMismatch, "cursor_mismatch"),
        (
            QueryError::BudgetExceeded { scanned: 42 },
            "budget_exceeded",
        ),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
    assert_eq!(
        QueryError::from(CursorError::Expired),
        QueryError::CursorExpired
    );
    assert_eq!(
        QueryError::from(CursorError::Mismatch),
        QueryError::CursorMismatch
    );
}

#[test]
fn query_validation_rejects_empty_overlong_and_bad_limits() {
    let g1 = graph(1);
    let snap = Snapshot::new(vec![assertion(1, 0, g1, "a", "p", "b", None)]);
    let policy = FixedPolicy {
        allowed: vec![g1],
        authority_gen: 0,
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };

    let empty = Query {
        patterns: vec![],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert!(matches!(
        run(&empty, &snap, &policy, &Profile::INITIAL),
        Err(QueryError::InvalidPattern(_))
    ));

    let too_many = Query {
        patterns: vec![TriplePattern::default(); MAX_PATTERNS + 1],
        projection: vec![],
        limit: None,
        cursor: None,
    };
    assert!(matches!(
        run(&too_many, &snap, &policy, &Profile::INITIAL),
        Err(QueryError::InvalidPattern(_))
    ));

    let zero_limit = Query {
        patterns: vec![TriplePattern::default()],
        projection: vec![],
        limit: Some(0),
        cursor: None,
    };
    assert!(matches!(
        run(&zero_limit, &snap, &policy, &Profile::INITIAL),
        Err(QueryError::InvalidPattern(_))
    ));

    let over_ceiling = Query {
        patterns: vec![TriplePattern::default()],
        projection: vec![],
        limit: Some(Profile::INITIAL.row_ceiling + 1),
        cursor: None,
    };
    assert!(matches!(
        run(&over_ceiling, &snap, &policy, &Profile::INITIAL),
        Err(QueryError::InvalidPattern(_))
    ));
}

#[test]
fn query_join_projection_and_keyset_pagination_determinism() {
    let g1 = graph(1);
    let src = Some(env_id(99));
    let snap = Snapshot::new(vec![
        assertion(1, 0, g1, "alice", "knows", "bob", src),
        assertion(1, 1, g1, "alice", "knows", "carol", src),
        assertion(2, 0, g1, "bob", "role", "admin", None),
        assertion(2, 1, g1, "carol", "role", "editor", None),
    ]);
    let policy = FixedPolicy {
        allowed: vec![g1],
        authority_gen: 3,
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };

    let mid = Variable::new("mid").unwrap();
    let role = Variable::new("role").unwrap();
    let base_query = Query {
        patterns: vec![
            TriplePattern {
                graph: Some(g1),
                subject: Some(TermPattern::Exact(typed(1, "alice"))),
                predicate: Some(TermPattern::Exact(typed(2, "knows"))),
                object: Some(TermPattern::Var(mid.clone())),
            },
            TriplePattern {
                graph: Some(g1),
                subject: Some(TermPattern::Var(mid.clone())),
                predicate: Some(TermPattern::Exact(typed(2, "role"))),
                object: Some(TermPattern::Var(role.clone())),
            },
        ],
        projection: vec![mid, role],
        limit: Some(1),
        cursor: None,
    };

    let page1 = run(&base_query, &snap, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(page1.rows.len(), 1);
    assert!(!page1.complete);
    let cursor = page1.next_cursor.clone().expect("expected keyset cursor");
    assert_eq!(
        page1.rows[0].values,
        vec![typed(1, "bob"), typed(1, "admin")]
    );
    assert_eq!(page1.rows[0].matched.len(), 2);
    assert_eq!(page1.rows[0].matched[0].source_record, src);

    let mut page2_query = base_query.clone();
    page2_query.cursor = Some(cursor);
    let page2 = run(&page2_query, &snap, &policy, &Profile::INITIAL).unwrap();
    assert_eq!(page2.rows.len(), 1);
    assert!(page2.complete);
    assert!(page2.next_cursor.is_none());
    assert_eq!(page2.snapshot, page1.snapshot);
    assert_eq!(
        page2.rows[0].values,
        vec![typed(1, "carol"), typed(1, "editor")]
    );
}

#[test]
fn query_disclosure_profiles_and_authority_generation_binding() {
    let g_ok = graph(10);
    let g_denied = graph(20);
    let snap = Snapshot::new(vec![
        assertion(1, 0, g_ok, "a", "p", "b", None),
        assertion(2, 0, g_ok, "a", "p", "c", None),
        assertion(3, 0, g_denied, "secret", "p", "val", None),
    ]);

    let named_denied = Query {
        patterns: vec![TriplePattern {
            graph: Some(g_denied),
            subject: None,
            predicate: None,
            object: None,
        }],
        projection: vec![],
        limit: Some(10),
        cursor: None,
    };

    let disclose_policy = FixedPolicy {
        allowed: vec![g_ok],
        authority_gen: 1,
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };
    assert_eq!(
        run(&named_denied, &snap, &disclose_policy, &Profile::INITIAL).unwrap_err(),
        QueryError::UnauthorizedGraph
    );

    let low_policy = FixedPolicy {
        allowed: vec![g_ok],
        authority_gen: 1,
        disclosure: DisclosureProfile::LowDisclosure,
    };
    let low_page = run(&named_denied, &snap, &low_policy, &Profile::INITIAL).unwrap();
    assert!(low_page.rows.is_empty());
    assert!(low_page.complete);
    assert_eq!(low_page.cost.scanned, 0);

    let paged_ok = Query {
        patterns: vec![TriplePattern {
            graph: Some(g_ok),
            subject: None,
            predicate: None,
            object: None,
        }],
        projection: vec![],
        limit: Some(1),
        cursor: None,
    };
    let first = run(&paged_ok, &snap, &disclose_policy, &Profile::INITIAL).unwrap();
    let stale_policy = FixedPolicy {
        allowed: vec![g_ok],
        authority_gen: 2,
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };
    let mut resume_query = paged_ok;
    resume_query.cursor = first.next_cursor;
    let err = run(&resume_query, &snap, &stale_policy, &Profile::INITIAL).unwrap_err();
    assert!(matches!(
        err,
        QueryError::CursorExpired | QueryError::CursorMismatch
    ));
}

#[test]
fn query_budget_exceeded_and_digest_helpers() {
    let g1 = graph(1);
    let a1 = assertion(1, 0, g1, "s1", "p", "o1", None);
    let a2 = assertion(1, 1, g1, "s2", "p", "o2", None);
    let snap = Snapshot::new(vec![a1.clone(), a2]);
    let policy = FixedPolicy {
        allowed: vec![g1],
        authority_gen: 0,
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };
    let tight = Profile {
        page_default: 10,
        row_ceiling: 10,
        max_steps: 1,
    };
    let q = Query {
        patterns: vec![TriplePattern {
            graph: Some(g1),
            subject: None,
            predicate: None,
            object: None,
        }],
        projection: vec![],
        limit: Some(10),
        cursor: None,
    };
    assert!(matches!(
        run(&q, &snap, &policy, &tight),
        Err(QueryError::BudgetExceeded { .. })
    ));

    let s_bytes = canonical_term_bytes(&a1.triple.subject).unwrap();
    let p_bytes = canonical_term_bytes(&a1.triple.predicate).unwrap();
    let o_bytes = canonical_term_bytes(&a1.triple.object).unwrap();
    assert_eq!(
        assertion_triple_digest(&a1.triple),
        raw_triple_digest(&s_bytes, &p_bytes, &o_bytes)
    );

    let scope_a = scope_hash(&[*g1.as_bytes()]);
    let scope_b = scope_hash(&[*graph(2).as_bytes()]);
    assert_eq!(scope_a, scope_hash(&[*g1.as_bytes()]));
    assert_ne!(scope_a, scope_b);
}
