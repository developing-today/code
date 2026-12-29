//! Issue #25179 — materialized-view UNIQUE index audit for
//! REFRESH MATERIALIZED VIEW CONCURRENTLY.
//!
//! Oracle: the PostgreSQL `REFRESH MATERIALIZED VIEW`
//! documentation contract, as the issue restates it —
//! CONCURRENTLY (the form that avoids the ACCESS EXCLUSIVE lock
//! and its reader stalls) requires at least one UNIQUE index
//! that is full-row (not partial) and column-only, and cannot
//! run inside a transaction block.

use idp_provider::pg_matview_lint::{
    MatviewDef, MatviewIndex, MatviewViolation, RefreshPlan, audit_matview, audit_refresh,
};

fn index(name: &str) -> MatviewIndex {
    MatviewIndex {
        name: name.to_string(),
        unique: true,
        columns: vec!["id".to_string()],
        has_expression: false,
        predicate: None,
        valid: true,
    }
}

fn view(indexes: Vec<MatviewIndex>) -> MatviewDef {
    MatviewDef {
        name: "report_mv".to_string(),
        indexes,
    }
}

#[test]
fn full_row_column_only_unique_index_qualifies() {
    let v = view(vec![index("report_mv_pkey")]);
    assert_eq!(audit_matview(&v), Vec::new());
    assert_eq!(
        v.qualifying_index().map(|ix| ix.name.as_str()),
        Some("report_mv_pkey")
    );
}

#[test]
fn no_unique_index_fails_the_audit() {
    let mut plain = index("report_mv_lookup");
    plain.unique = false;
    let v = view(vec![plain]);
    assert_eq!(
        audit_matview(&v),
        vec![MatviewViolation::NoUniqueIndex {
            matview: "report_mv".to_string()
        }]
    );
    // And a view with no indexes at all fails the same way.
    assert_eq!(
        audit_matview(&view(vec![])),
        vec![MatviewViolation::NoUniqueIndex {
            matview: "report_mv".to_string()
        }]
    );
}

#[test]
fn partial_unique_index_does_not_cover_all_rows() {
    let mut partial = index("report_mv_recent_uq");
    partial.predicate = Some("created_at > now() - interval '7 days'".to_string());
    let v = view(vec![partial]);
    assert_eq!(
        audit_matview(&v),
        vec![MatviewViolation::UniqueIndexPartial {
            matview: "report_mv".to_string(),
            index: "report_mv_recent_uq".to_string()
        }]
    );
}

#[test]
fn expression_unique_index_is_not_column_only() {
    let mut expr = index("report_mv_lower_email_uq");
    expr.columns = vec![];
    expr.has_expression = true;
    let v = view(vec![expr]);
    assert_eq!(
        audit_matview(&v),
        vec![MatviewViolation::UniqueIndexExpression {
            matview: "report_mv".to_string(),
            index: "report_mv_lower_email_uq".to_string()
        }]
    );
}

#[test]
fn invalid_unique_index_does_not_qualify() {
    let mut invalid = index("report_mv_failed_uq");
    invalid.valid = false;
    let v = view(vec![invalid]);
    assert_eq!(
        audit_matview(&v),
        vec![MatviewViolation::UniqueIndexInvalid {
            matview: "report_mv".to_string(),
            index: "report_mv_failed_uq".to_string()
        }]
    );
}

#[test]
fn one_qualifying_index_among_others_is_enough() {
    let mut partial = index("report_mv_partial_uq");
    partial.predicate = Some("active".to_string());
    let v = view(vec![partial, index("report_mv_pkey")]);
    assert_eq!(audit_matview(&v), Vec::new());
}

#[test]
fn concurrent_refresh_plan_rules() {
    let good = view(vec![index("report_mv_pkey")]);
    let bare = view(vec![]);
    let concurrent = RefreshPlan {
        matview: "report_mv".to_string(),
        concurrently: true,
        in_transaction: false,
    };
    assert_eq!(audit_refresh(&good, &concurrent), Vec::new());
    assert_eq!(
        audit_refresh(&bare, &concurrent),
        vec![MatviewViolation::ConcurrentlyWithoutQualifyingIndex {
            matview: "report_mv".to_string()
        }]
    );

    let in_tx = RefreshPlan {
        in_transaction: true,
        ..concurrent.clone()
    };
    assert_eq!(
        audit_refresh(&good, &in_tx),
        vec![MatviewViolation::ConcurrentlyInTransaction {
            matview: "report_mv".to_string()
        }]
    );

    // A plain (locking) refresh is deployable regardless: the
    // audit never blocks it, it only gates the CONCURRENTLY form.
    let plain = RefreshPlan {
        matview: "report_mv".to_string(),
        concurrently: false,
        in_transaction: true,
    };
    assert_eq!(audit_refresh(&bare, &plain), Vec::new());
}
