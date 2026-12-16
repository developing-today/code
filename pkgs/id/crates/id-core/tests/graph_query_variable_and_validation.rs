#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{
    GraphReadPolicy, MAX_PATTERNS, MAX_VARIABLE_BYTES, Profile, Query, QueryError, Snapshot,
    TermPattern, TriplePattern, Variable, run,
};
use id_core::signed_envelope::LogicalGraphId;

struct AllowAll;
impl GraphReadPolicy for AllowAll {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        true
    }
}

#[test]
fn variable_name_validation_enforces_identifier_and_length_bounds() {
    assert_eq!(Variable::new("x_1").unwrap().name(), "x_1");
    let max_name = "v".repeat(MAX_VARIABLE_BYTES);
    assert_eq!(Variable::new(&max_name).unwrap().name(), max_name);

    let over_max = "v".repeat(MAX_VARIABLE_BYTES + 1);
    for bad in ["", &over_max, "bad-name", "has space", "a.b"] {
        assert!(matches!(
            Variable::new(bad),
            Err(QueryError::InvalidPattern(_))
        ));
    }
}

#[test]
fn query_validation_rejects_empty_too_many_unmentioned_and_bad_limit() {
    let snap = Snapshot::new(Vec::new());
    let policy = AllowAll;
    let profile = Profile {
        page_default: 10,
        row_ceiling: 25,
        max_steps: 1_000,
    };

    // Empty patterns
    let empty = Query {
        patterns: Vec::new(),
        projection: Vec::new(),
        limit: None,
        cursor: None,
    };
    assert!(matches!(
        run(&empty, &snap, &policy, &profile),
        Err(QueryError::InvalidPattern(_))
    ));

    // Too many patterns (> MAX_PATTERNS)
    let too_many = Query {
        patterns: vec![TriplePattern::default(); MAX_PATTERNS + 1],
        projection: Vec::new(),
        limit: Some(1),
        cursor: None,
    };
    assert!(matches!(
        run(&too_many, &snap, &policy, &profile),
        Err(QueryError::InvalidPattern(_))
    ));

    // Unmentioned projected variable
    let x = Variable::new("x").unwrap();
    let y = Variable::new("y").unwrap();
    let unmentioned = Query {
        patterns: vec![TriplePattern {
            subject: Some(TermPattern::Var(x)),
            ..TriplePattern::default()
        }],
        projection: vec![y],
        limit: Some(1),
        cursor: None,
    };
    assert!(matches!(
        run(&unmentioned, &snap, &policy, &profile),
        Err(QueryError::InvalidPattern(_))
    ));

    // Limit 0 and limit > row_ceiling
    for bad_limit in [0_u32, 26] {
        let q = Query {
            patterns: vec![TriplePattern::default()],
            projection: Vec::new(),
            limit: Some(bad_limit),
            cursor: None,
        };
        assert!(matches!(
            run(&q, &snap, &policy, &profile),
            Err(QueryError::InvalidPattern(_))
        ));
    }
}
