//! PostgreSQL materialized-view audit for
//! `REFRESH MATERIALIZED VIEW CONCURRENTLY` (issue #25179).
//!
//! A plain `REFRESH MATERIALIZED VIEW` takes an ACCESS EXCLUSIVE
//! lock, so readers stall for the whole rebuild. The CONCURRENTLY
//! form avoids that lock, but PostgreSQL grants it only under a
//! strict contract (REFRESH MATERIALIZED VIEW documentation):
//!
//! - the materialized view has at least one UNIQUE index that
//!   can identify every row — this audit requires the index to
//!   be **full-row** (not partial: no `WHERE` predicate, so it
//!   covers all rows) and **column-only** (its key is plain
//!   columns, not expressions), and **valid** (not the leftover
//!   of a failed concurrent build);
//! - CONCURRENTLY is not executed inside a transaction block.
//!
//! This module audits index/refresh definitions against that
//! contract before a scheduled refresh is deployed, so the
//! failure is found in review instead of at refresh time (where
//! the refresh errors out) or, worse, in a fallback to the
//! locking form (where readers stall).

/// One index defined on a materialized view, reduced to the
/// properties the CONCURRENTLY contract judges.
#[derive(Clone, Debug)]
pub struct MatviewIndex {
    pub name: String,
    pub unique: bool,
    /// Plain column names in the index key, in order.
    pub columns: Vec<String>,
    /// The key contains at least one expression (e.g.
    /// `lower(email)`), so it is not column-only.
    pub has_expression: bool,
    /// `WHERE` predicate of a partial index; `Some` means the
    /// index does not cover all rows.
    pub predicate: Option<String>,
    /// The index finished building and is usable
    /// (`indisvalid`); an invalid unique index does not count.
    pub valid: bool,
}

impl MatviewIndex {
    /// Whether this single index satisfies the CONCURRENTLY
    /// requirement on its own: unique, full-row, column-only,
    /// valid, and keyed on at least one column.
    pub fn qualifies_for_concurrently(&self) -> bool {
        self.unique
            && !self.columns.is_empty()
            && !self.has_expression
            && self.predicate.is_none()
            && self.valid
    }
}

/// A materialized view and its indexes.
#[derive(Clone, Debug)]
pub struct MatviewDef {
    pub name: String,
    pub indexes: Vec<MatviewIndex>,
}

impl MatviewDef {
    /// The qualifying unique index, if one exists.
    pub fn qualifying_index(&self) -> Option<&MatviewIndex> {
        self.indexes
            .iter()
            .find(|ix| ix.qualifies_for_concurrently())
    }
}

/// One way a materialized view or a planned refresh fails the
/// CONCURRENTLY contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatviewViolation {
    /// No index qualifies, for the most specific reason found:
    /// there is no unique index at all.
    NoUniqueIndex { matview: String },
    /// A unique index exists but every candidate is partial
    /// (carries a `WHERE` predicate), so none covers all rows.
    UniqueIndexPartial { matview: String, index: String },
    /// A unique, full-row index exists but its key is built
    /// from expressions rather than plain columns.
    UniqueIndexExpression { matview: String, index: String },
    /// A unique, full-row, column-only index exists but is not
    /// valid (failed build), so it cannot identify rows.
    UniqueIndexInvalid { matview: String, index: String },
    /// The refresh itself asks for CONCURRENTLY inside a
    /// transaction block, which PostgreSQL forbids outright.
    ConcurrentlyInTransaction { matview: String },
    /// The refresh asks for CONCURRENTLY but no index qualifies.
    ConcurrentlyWithoutQualifyingIndex { matview: String },
}

/// Audit one materialized view's indexes: empty when some index
/// qualifies. When none qualifies, the violation names the
/// closest miss, in contract order — a view whose only unique
/// index is partial is told so, not merely told it has none.
pub fn audit_matview(view: &MatviewDef) -> Vec<MatviewViolation> {
    if view.qualifying_index().is_some() {
        return Vec::new();
    }
    let unique: Vec<&MatviewIndex> = view.indexes.iter().filter(|ix| ix.unique).collect();
    if unique.is_empty() {
        return vec![MatviewViolation::NoUniqueIndex {
            matview: view.name.clone(),
        }];
    }
    let full_row: Vec<&&MatviewIndex> =
        unique.iter().filter(|ix| ix.predicate.is_none()).collect();
    if full_row.is_empty() {
        return vec![MatviewViolation::UniqueIndexPartial {
            matview: view.name.clone(),
            index: unique[0].name.clone(),
        }];
    }
    let column_only: Vec<&&&MatviewIndex> =
        full_row.iter().filter(|ix| !ix.has_expression).collect();
    if column_only.is_empty() {
        return vec![MatviewViolation::UniqueIndexExpression {
            matview: view.name.clone(),
            index: full_row[0].name.clone(),
        }];
    }
    vec![MatviewViolation::UniqueIndexInvalid {
        matview: view.name.clone(),
        index: column_only[0].name.clone(),
    }]
}

/// A planned refresh of one materialized view.
#[derive(Clone, Debug)]
pub struct RefreshPlan {
    pub matview: String,
    pub concurrently: bool,
    pub in_transaction: bool,
}

/// Audit a planned refresh against its view definition: a
/// non-concurrent refresh is always deployable (it merely takes
/// the lock); a concurrent one must clear both the
/// transaction-block rule and the qualifying-index rule.
pub fn audit_refresh(view: &MatviewDef, plan: &RefreshPlan) -> Vec<MatviewViolation> {
    if !plan.concurrently {
        return Vec::new();
    }
    let mut violations = Vec::new();
    if plan.in_transaction {
        violations.push(MatviewViolation::ConcurrentlyInTransaction {
            matview: plan.matview.clone(),
        });
    }
    if view.qualifying_index().is_none() {
        violations.push(MatviewViolation::ConcurrentlyWithoutQualifyingIndex {
            matview: plan.matview.clone(),
        });
    }
    violations
}
