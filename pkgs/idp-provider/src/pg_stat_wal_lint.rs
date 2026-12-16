//! PostgreSQL 18 `pg_stat_wal` exporter compatibility lint
//! (issue #25455).
//!
//! Oracle: PostgreSQL 18 removed the `wal_write`, `wal_sync`,
//! `wal_write_time` and `wal_sync_time` columns from
//! `pg_stat_wal` (the counters moved to `pg_stat_io`). A custom
//! SQL metrics collector that still selects any of them breaks
//! the moment the server is upgraded — unless the query is
//! guarded by a `server_version_num` check that redirects
//! PG18+ reads to `pg_stat_io`. An unguarded reference is a
//! latent exporter outage; a guard without the redirect still
//! serves the removed columns on PG18+.

/// Columns removed from `pg_stat_wal` in PostgreSQL 18.
pub const REMOVED_PG18_WAL_COLUMNS: [&str; 4] =
    ["wal_write", "wal_sync", "wal_write_time", "wal_sync_time"];

/// One custom SQL metrics collector, reduced to the policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalCollector {
    pub name: String,
    /// The collector's SQL text.
    pub sql: String,
    /// Whether the collector branches on `server_version_num`.
    pub server_version_num_guard: bool,
    /// Whether the PG18+ branch reads `pg_stat_io` instead of the
    /// removed `pg_stat_wal` columns.
    pub pg18_uses_pg_stat_io: bool,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PgStatWalRule {
    /// A removed PG18 column is referenced with no
    /// `server_version_num` guard at all.
    RemovedColumnUnguarded,
    /// A guard exists but the PG18+ path does not redirect to
    /// `pg_stat_io`.
    MissingPgStatIoRedirect,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PgStatWalFinding {
    pub rule: PgStatWalRule,
    pub detail: String,
}

/// Removed PG18 columns referenced by a SQL text.
#[must_use]
pub fn removed_columns_referenced(sql: &str) -> Vec<&'static str> {
    let tokens: Vec<&str> = sql
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .collect();
    REMOVED_PG18_WAL_COLUMNS
        .iter()
        .copied()
        .filter(|c| tokens.contains(c))
        .collect()
}

/// Lint one collector.
#[must_use]
pub fn lint_wal_collector(c: &WalCollector) -> Vec<PgStatWalFinding> {
    let mut out = Vec::new();
    let removed = removed_columns_referenced(&c.sql);
    if removed.is_empty() {
        return out;
    }
    if !c.server_version_num_guard {
        out.push(PgStatWalFinding {
            rule: PgStatWalRule::RemovedColumnUnguarded,
            detail: format!(
                "{}: references PG18-removed pg_stat_wal columns {removed:?} with no server_version_num guard; the collector breaks on PostgreSQL 18",
                c.name
            ),
        });
    } else if !c.pg18_uses_pg_stat_io {
        out.push(PgStatWalFinding {
            rule: PgStatWalRule::MissingPgStatIoRedirect,
            detail: format!(
                "{}: server_version_num guard does not redirect PG18+ reads of {removed:?} to pg_stat_io",
                c.name
            ),
        });
    }
    out
}

/// Lint a collector set.
#[must_use]
pub fn lint_wal_collectors(cs: &[WalCollector]) -> Vec<PgStatWalFinding> {
    cs.iter().flat_map(lint_wal_collector).collect()
}
