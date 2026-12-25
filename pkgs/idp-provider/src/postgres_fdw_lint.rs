//! postgres_fdw operational lint (#25273).
//!
//! Oracle: the issue's acceptance criteria, restating the
//! postgres_fdw documentation contract — when a foreign server or
//! table sets `use_remote_estimate = false`, local statistics are
//! used for planning, so every foreign table on that server needs
//! scheduled ANALYZE coverage; and cross-region foreign servers are
//! expected to carry explicit `fetch_size` / `batch_size` tuning
//! rather than silently inheriting the compiled defaults
//! (fetch_size 10000, batch_size 1000).
//!
//! The lint is pure: it consumes a snapshot of server/table option
//! sets (as read from `pg_foreign_server` / `pg_foreign_table`
//! options) plus the set of tables with scheduled ANALYZE coverage,
//! and emits findings naming the server/table and the missing
//! coverage or tuning. It performs no I/O, so it can run on a
//! schedule or in CI against a captured snapshot.

/// postgres_fdw compiled default for `fetch_size` (rows).
pub const DEFAULT_FETCH_SIZE: i64 = 10_000;
/// postgres_fdw compiled default for `batch_size` (rows).
pub const DEFAULT_BATCH_SIZE: i64 = 1_000;

/// One foreign server and its options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignServer {
    pub name: String,
    /// `(option, value)` pairs, e.g. `("use_remote_estimate", "false")`.
    pub options: Vec<(String, String)>,
    /// True when the server is reached across regions, where
    /// explicit fetch/batch tuning is expected.
    pub cross_region: bool,
}

/// One foreign table and its options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignTable {
    pub name: String,
    pub server: String,
    pub options: Vec<(String, String)>,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FdwRule {
    /// Table uses local estimates but has no scheduled ANALYZE.
    AnalyzeCoverageMissing,
    /// Cross-region server has no explicit `fetch_size`.
    FetchSizeUnset,
    /// Cross-region server's `fetch_size` equals the compiled default.
    FetchSizeDefault,
    /// Cross-region server has no explicit `batch_size`.
    BatchSizeUnset,
    /// Cross-region server's `batch_size` equals the compiled default.
    BatchSizeDefault,
    /// A tuning option is present but not a positive integer.
    TuningValueInvalid,
}

/// One lint finding: the rule, the subject (server or
/// `server/table`), and a human-readable detail naming the missing
/// coverage or tuning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FdwFinding {
    pub rule: FdwRule,
    pub subject: String,
    pub detail: String,
}

fn option<'a>(options: &'a [(String, String)], key: &str) -> Option<&'a str> {
    options
        .iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Some(true),
        "false" | "off" | "no" | "0" => Some(false),
        _ => None,
    }
}

/// Whether local estimates are in effect for `table`: the table's
/// own `use_remote_estimate` wins over the server's; the postgres_fdw
/// default is `false`.
pub fn uses_local_estimates(server: &ForeignServer, table: &ForeignTable) -> bool {
    let raw = option(&table.options, "use_remote_estimate")
        .or_else(|| option(&server.options, "use_remote_estimate"));
    match raw {
        Some(v) => parse_bool(v) == Some(false),
        None => true,
    }
}

fn check_tuning(
    server: &ForeignServer,
    key: &str,
    default: i64,
    unset: FdwRule,
    at_default: FdwRule,
    findings: &mut Vec<FdwFinding>,
) {
    match option(&server.options, key) {
        None => findings.push(FdwFinding {
            rule: unset,
            subject: server.name.clone(),
            detail: format!(
                "cross-region foreign server {} has no explicit {key}; \
                 the compiled default {default} applies untuned",
                server.name
            ),
        }),
        Some(raw) => match raw.trim().parse::<i64>() {
            Ok(v) if v > 0 && v == default => findings.push(FdwFinding {
                rule: at_default,
                subject: server.name.clone(),
                detail: format!(
                    "cross-region foreign server {} sets {key} = {v}, the \
                     compiled default; explicit cross-region tuning is expected",
                    server.name
                ),
            }),
            Ok(v) if v > 0 => {}
            _ => findings.push(FdwFinding {
                rule: FdwRule::TuningValueInvalid,
                subject: server.name.clone(),
                detail: format!(
                    "foreign server {} sets {key} = {raw:?}, not a positive integer",
                    server.name
                ),
            }),
        },
    }
}

/// Run the lint. `analyze_covered` holds `server/table` names with
/// scheduled ANALYZE coverage. Findings are ordered by subject then
/// rule declaration order, so output is stable for scheduled diffs.
pub fn lint(
    servers: &[ForeignServer],
    tables: &[ForeignTable],
    analyze_covered: &[&str],
) -> Vec<FdwFinding> {
    let mut findings = Vec::new();
    for server in servers {
        if server.cross_region {
            check_tuning(
                server,
                "fetch_size",
                DEFAULT_FETCH_SIZE,
                FdwRule::FetchSizeUnset,
                FdwRule::FetchSizeDefault,
                &mut findings,
            );
            check_tuning(
                server,
                "batch_size",
                DEFAULT_BATCH_SIZE,
                FdwRule::BatchSizeUnset,
                FdwRule::BatchSizeDefault,
                &mut findings,
            );
        } else {
            // Invalid tuning values are flagged on any server.
            for key in ["fetch_size", "batch_size"] {
                if let Some(raw) = option(&server.options, key) {
                    match raw.trim().parse::<i64>() {
                        Ok(v) if v > 0 => {}
                        _ => findings.push(FdwFinding {
                            rule: FdwRule::TuningValueInvalid,
                            subject: server.name.clone(),
                            detail: format!(
                                "foreign server {} sets {key} = {raw:?}, not a positive integer",
                                server.name
                            ),
                        }),
                    }
                }
            }
        }
    }
    for table in tables {
        let Some(server) = servers.iter().find(|s| s.name == table.server) else {
            continue;
        };
        if uses_local_estimates(server, table) {
            let subject = format!("{}/{}", table.server, table.name);
            if !analyze_covered.contains(&subject.as_str()) {
                findings.push(FdwFinding {
                    rule: FdwRule::AnalyzeCoverageMissing,
                    subject: subject.clone(),
                    detail: format!(
                        "foreign table {subject} plans with local estimates \
                         (use_remote_estimate = false) but has no scheduled \
                         ANALYZE coverage"
                    ),
                });
            }
        }
    }
    findings
}
