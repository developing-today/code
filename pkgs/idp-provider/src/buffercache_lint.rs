//! PostgreSQL pg_buffercache telemetry migration lint (issue #25428).
//!
//! Oracles: the `pg_buffercache` view returns one row per buffer
//! in `shared_buffers` — a periodic scan of it walks (and briefly
//! locks) the whole buffer pool, so its cost grows linearly with
//! the pool. `pg_buffercache_summary()` returns exactly one row
//! and `pg_buffercache_usage_counts()` at most one row per usage
//! count value (0..=5) plus the unused bucket — a constant-size
//! result no matter how large the pool is. A periodic telemetry
//! query that needs only aggregate data therefore never needs
//! the full view; one that genuinely needs per-buffer detail
//! must carry a recorded exception instead.

/// Which buffer-cache source a telemetry query reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuffercacheSource {
    /// A scan of the full per-buffer `pg_buffercache` view.
    FullView,
    /// `pg_buffercache_summary()` — one aggregate row.
    Summary,
    /// `pg_buffercache_usage_counts()` — a constant few rows.
    UsageCounts,
}

/// One telemetry query in the estate's tooling or runbooks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TelemetryQuery {
    pub name: String,
    pub source: BuffercacheSource,
    /// Runs on a schedule (the overhead the migration targets).
    pub periodic: bool,
    /// Genuinely needs per-buffer rows the summary cannot give.
    pub needs_per_buffer_detail: bool,
    /// A recorded reason this query is exempt from migration.
    pub exception: Option<String>,
}

/// The migration rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuffercacheRule {
    /// A periodic full-view scan the summary functions suffice
    /// for, with no recorded exception.
    PeriodicFullViewScan,
    /// A query claims per-buffer need but reads a summary
    /// source — its consumers are silently losing detail.
    DetailQueryOnSummarySource,
}

/// One migration finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuffercacheFinding {
    pub rule: BuffercacheRule,
    pub detail: String,
}

/// Rows a summary-source query returns at most, regardless of
/// pool size: 1 for the summary, 7 for usage counts (usage
/// counts 0..=5 plus unused).
#[must_use]
pub fn summary_row_upper_bound(source: BuffercacheSource) -> Option<usize> {
    match source {
        BuffercacheSource::FullView => None,
        BuffercacheSource::Summary => Some(1),
        BuffercacheSource::UsageCounts => Some(7),
    }
}

/// Lint one telemetry query.
#[must_use]
pub fn lint_query(query: &TelemetryQuery) -> Vec<BuffercacheFinding> {
    let mut out = Vec::new();
    if query.periodic
        && query.source == BuffercacheSource::FullView
        && !query.needs_per_buffer_detail
        && query.exception.is_none()
    {
        out.push(BuffercacheFinding {
            rule: BuffercacheRule::PeriodicFullViewScan,
            detail: format!(
                "{}: periodic full pg_buffercache scan; pg_buffercache_summary()/pg_buffercache_usage_counts() suffice",
                query.name
            ),
        });
    }
    if query.needs_per_buffer_detail && query.source != BuffercacheSource::FullView {
        out.push(BuffercacheFinding {
            rule: BuffercacheRule::DetailQueryOnSummarySource,
            detail: format!(
                "{}: needs per-buffer detail but reads a summary source",
                query.name
            ),
        });
    }
    out
}

/// Lint every query; an empty result is a migrated estate.
#[must_use]
pub fn lint_queries(queries: &[TelemetryQuery]) -> Vec<BuffercacheFinding> {
    queries.iter().flat_map(lint_query).collect()
}
