//! Stage 3 of the sensitivity-ladder rename (#13506): the explicit,
//! reversible migration that rewrites explicitly rung-typed published
//! labels between the legacy spellings ([`crate::filters::SENS_ORDER`])
//! and the canonical ladder names
//! ([`crate::filters::CANONICAL_SENS_ORDER`]).
//!
//! The migration runs over a published corpus database's `chunks` and
//! `session_labels` tables — the two tables whose `sensitivity` column
//! is rung-typed (stage 2 dual-reads exactly these). It never touches
//! staging databases: their unversioned tier fields keep the corpus
//! tier vocabulary, which the #13506 decision keeps distinct from the
//! rung ladder.
//!
//! Safety properties, all enforced before any write:
//!
//! - Every non-null label in an eligible table must parse as a rung in
//!   one of the two spelling sets. A value from neither (say the tier
//!   word `secret`) aborts the migration with no writes — the column
//!   is not purely rung-typed, so a blind rewrite could lower a
//!   chunk's classification.
//! - A real run rewrites inside one transaction and re-scans before
//!   committing: any source spelling left over rolls the whole
//!   migration back.
//! - The migration is idempotent (a second forward run rewrites 0
//!   rows) and reversible: [`MigrationDirection::Rollback`] applies
//!   the exact inverse map. Dual-read (stage 2) stays on throughout,
//!   so readers never see a half-migrated database fail.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;

use crate::error::{Error, Result};
use crate::filters::Sensitivity;

/// Published-corpus tables whose `sensitivity` column is explicitly
/// rung-typed (#13506 stage 2). A table takes part in the migration
/// only when it exists and carries that column.
pub const PUBLISHED_LABEL_TABLES: [&str; 2] = ["chunks", "session_labels"];

const LABEL_COLUMN: &str = "sensitivity";

/// Which way a migration run rewrites the labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationDirection {
    /// Legacy spellings → canonical ladder names.
    Forward,
    /// Canonical ladder names → legacy spellings (undoes Forward).
    Rollback,
}

impl MigrationDirection {
    /// The spelling this direction rewrites a rung to.
    fn target(self, rung: Sensitivity) -> &'static str {
        match self {
            MigrationDirection::Forward => rung.canonical_name(),
            MigrationDirection::Rollback => rung.name(),
        }
    }

    /// The spelling this direction rewrites a rung from.
    fn source(self, rung: Sensitivity) -> &'static str {
        match self {
            MigrationDirection::Forward => rung.name(),
            MigrationDirection::Rollback => rung.canonical_name(),
        }
    }
}

/// What a migration did (or, for a dry run, would do) to one table.
#[derive(Debug, Clone, Default, Serialize)]
pub struct TableMigrationReport {
    pub table: String,
    /// Source spelling → rows rewritten to the target spelling.
    pub rewritten: BTreeMap<String, u64>,
    /// Rows already carrying the target spelling for their rung.
    pub already_target: u64,
    /// Rows with a NULL label (left alone; counted for visibility).
    pub null_labels: u64,
    /// Every row in the table.
    pub total_rows: u64,
}

/// The outcome of one migration run, as printed by the
/// `atlas-stage migrate-labels` verb.
#[derive(Debug, Clone, Serialize)]
pub struct LabelMigrationReport {
    pub direction: MigrationDirection,
    pub dry_run: bool,
    pub tables: Vec<TableMigrationReport>,
    pub total_rewritten: u64,
}

/// Does `table` exist and carry a `sensitivity` column?
fn label_table_eligible(conn: &Connection, table: &str) -> Result<bool> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| Error::backend(format!("label migration: table probe: {e}")))?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| Error::backend(format!("label migration: table probe: {e}")))?;
    for column in columns {
        if column.map_err(|e| Error::backend(format!("label migration: table probe: {e}")))?
            == LABEL_COLUMN
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The label distribution of one eligible table: (label, rows), with
/// `None` for NULL labels.
fn scan_labels(conn: &Connection, table: &str) -> Result<Vec<(Option<String>, u64)>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {LABEL_COLUMN}, COUNT(*) FROM {table} GROUP BY {LABEL_COLUMN}"
        ))
        .map_err(|e| Error::backend(format!("label migration: label scan: {e}")))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, i64>(1)? as u64,
            ))
        })
        .map_err(|e| Error::backend(format!("label migration: label scan: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| Error::backend(format!("label migration: label scan: {e}")))?);
    }
    Ok(out)
}

/// Migrate the published labels of the database behind `conn`.
///
/// With `dry_run` set, the report describes the rewrites a real run
/// would make and nothing is written. See the module docs for the
/// safety properties enforced before any write.
pub fn migrate_published_labels(
    conn: &mut Connection,
    direction: MigrationDirection,
    dry_run: bool,
) -> Result<LabelMigrationReport> {
    let mut eligible = Vec::new();
    for table in PUBLISHED_LABEL_TABLES {
        if label_table_eligible(conn, table)? {
            eligible.push(table);
        }
    }
    if eligible.is_empty() {
        return Err(Error::fatal(
            "label migration: no published label tables (chunks / session_labels \
             with a sensitivity column) found — is this a published corpus database?",
        ));
    }

    // Pre-flight: scan every eligible table and validate every label
    // before writing anything.
    let mut scans: Vec<(&str, Vec<(Option<String>, u64)>)> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for table in &eligible {
        let scan = scan_labels(conn, table)?;
        for (label, _) in &scan {
            if let Some(label) = label
                && Sensitivity::from_published_name(label).is_none()
            {
                unknown.push(format!("{table}.{LABEL_COLUMN} = {label:?}"));
            }
        }
        scans.push((table, scan));
    }
    if !unknown.is_empty() {
        unknown.sort();
        unknown.dedup();
        return Err(Error::fatal(format!(
            "label migration: refusing to rewrite: {} label value(s) belong to neither \
             the legacy nor the canonical ladder spellings ({}); the column is not \
             purely rung-typed, so a blind rewrite could misclassify rows",
            unknown.len(),
            unknown.join(", ")
        )));
    }

    // Build the per-table reports from the pre-flight scan.
    let mut report = LabelMigrationReport {
        direction,
        dry_run,
        tables: Vec::new(),
        total_rewritten: 0,
    };
    for (table, scan) in &scans {
        let mut table_report = TableMigrationReport {
            table: (*table).to_string(),
            ..Default::default()
        };
        for (label, rows) in scan {
            table_report.total_rows += rows;
            match label {
                None => table_report.null_labels += rows,
                Some(label) => {
                    let rung = Sensitivity::from_published_name(label).ok_or_else(|| {
                        Error::backend("label migration: label vanished during migration")
                    })?;
                    if direction.target(rung) == label.as_str() {
                        table_report.already_target += rows;
                    } else {
                        *table_report.rewritten.entry(label.clone()).or_default() += rows;
                        report.total_rewritten += rows;
                    }
                }
            }
        }
        report.tables.push(table_report);
    }
    if dry_run {
        return Ok(report);
    }

    // Rewrite inside one transaction, then re-scan before committing:
    // no source spelling of a rewritten rung may survive.
    let tx = conn
        .transaction()
        .map_err(|e| Error::backend(format!("label migration: begin: {e}")))?;
    for table_report in &report.tables {
        for (from, expected) in &table_report.rewritten {
            let rung = Sensitivity::from_published_name(from).ok_or_else(|| {
                Error::backend("label migration: label vanished during migration")
            })?;
            let changed = tx
                .execute(
                    &format!(
                        "UPDATE {} SET {LABEL_COLUMN} = ?1 WHERE {LABEL_COLUMN} = ?2",
                        table_report.table
                    ),
                    params![direction.target(rung), from],
                )
                .map_err(|e| Error::backend(format!("label migration: rewrite: {e}")))?;
            if changed as u64 != *expected {
                return Err(Error::backend(format!(
                    "label migration: {}: expected to rewrite {expected} row(s) labelled \
                     {from:?}, rewrote {changed}; rolling back",
                    table_report.table
                )));
            }
        }
    }
    for table_report in &report.tables {
        for (label, _) in scan_labels(&tx, &table_report.table)? {
            if let Some(label) = label {
                let rung = Sensitivity::from_published_name(&label).ok_or_else(|| {
                    Error::backend("label migration: unverifiable label after rewrite")
                })?;
                if direction.source(rung) == label.as_str()
                    && table_report.rewritten.contains_key(label.as_str())
                {
                    return Err(Error::backend(format!(
                        "label migration: {}: source spelling {label:?} survived the \
                         rewrite; rolling back",
                        table_report.table
                    )));
                }
            }
        }
    }
    tx.commit()
        .map_err(|e| Error::backend(format!("label migration: commit: {e}")))?;
    Ok(report)
}

/// Open the published corpus database at `path` and migrate its
/// labels. A dry run opens the file read-only, so it cannot write;
/// a real run opens read-write without creating a missing file.
pub fn migrate_published_labels_at_path(
    path: &Path,
    direction: MigrationDirection,
    dry_run: bool,
) -> Result<LabelMigrationReport> {
    let flags = if dry_run {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let mut conn = Connection::open_with_flags(path, flags)
        .map_err(|e| Error::backend(format!("label migration: opening {}: {e}", path.display())))?;
    migrate_published_labels(&mut conn, direction, dry_run)
}

#[cfg(test)]
mod tests {
    // Oracle: the ladder map itself — SENS_ORDER[i] and
    // CANONICAL_SENS_ORDER[i] are the same rung, so after a forward
    // migration a table's label distribution must equal the original
    // distribution with every legacy spelling replaced by the
    // canonical spelling of its rung (and conversely for rollback).
    use super::*;

    /// A copy of a published corpus database, in memory: legacy,
    /// canonical, and NULL labels across both rung-typed tables.
    fn published_copy() -> Connection {
        let conn = Connection::open_in_memory().expect("memory db");
        conn.execute_batch(
            "CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL, \
                 sensitivity TEXT NOT NULL);
             CREATE TABLE session_labels (session_id TEXT PRIMARY KEY, \
                 sensitivity TEXT);
             INSERT INTO chunks (message_id, sensitivity) VALUES
                 ('m1', 'shareable'), ('m2', 'personal'), ('m3', 'personal'),
                 ('m4', 'local-only'), ('m5', 'secret-bearing'), ('m6', 'public');
             INSERT INTO session_labels (session_id, sensitivity) VALUES
                 ('s1', 'personal'), ('s2', 'secret-bearing'), ('s3', NULL);",
        )
        .expect("fixture");
        conn
    }

    fn distribution(conn: &Connection, table: &str) -> Vec<(Option<String>, u64)> {
        let mut rows = scan_labels(conn, table).expect("scan");
        rows.sort();
        rows
    }

    #[test]
    fn forward_rewrites_legacy_labels_to_canonical() {
        let mut conn = published_copy();
        let report =
            migrate_published_labels(&mut conn, MigrationDirection::Forward, false).expect("run");
        assert_eq!(report.total_rewritten, 7);
        assert_eq!(
            distribution(&conn, "chunks"),
            vec![
                (Some("internal".to_string()), 2),
                (Some("private".to_string()), 1),
                (Some("public".to_string()), 2),
                (Some("sensitive".to_string()), 1),
            ]
        );
        assert_eq!(
            distribution(&conn, "session_labels"),
            vec![
                (None, 1),
                (Some("internal".to_string()), 1),
                (Some("sensitive".to_string()), 1),
            ]
        );
        let chunks = &report.tables[0];
        assert_eq!(chunks.table, "chunks");
        assert_eq!(chunks.already_target, 1); // the pre-existing 'public' row
        assert_eq!(chunks.total_rows, 6);
        assert_eq!(report.tables[1].null_labels, 1);
    }

    #[test]
    fn forward_is_idempotent() {
        let mut conn = published_copy();
        migrate_published_labels(&mut conn, MigrationDirection::Forward, false).expect("first");
        let second = migrate_published_labels(&mut conn, MigrationDirection::Forward, false)
            .expect("second");
        assert_eq!(second.total_rewritten, 0);
    }

    #[test]
    fn rollback_restores_the_legacy_spellings() {
        let mut conn = published_copy();
        let before_chunks = distribution(&conn, "chunks");
        migrate_published_labels(&mut conn, MigrationDirection::Forward, false).expect("forward");
        let report =
            migrate_published_labels(&mut conn, MigrationDirection::Rollback, false).expect("back");
        // Every migrated row returns; the one natively-canonical 'public'
        // row also rewrites to 'shareable' — a rollback is the wholesale
        // inverse map, as documented.
        assert_eq!(report.total_rewritten, 8);
        assert_eq!(
            distribution(&conn, "chunks"),
            vec![
                (Some("local-only".to_string()), 1),
                (Some("personal".to_string()), 2),
                (Some("secret-bearing".to_string()), 1),
                (Some("shareable".to_string()), 2),
            ]
        );
        assert_ne!(before_chunks, distribution(&conn, "chunks"));
    }

    #[test]
    fn dry_run_reports_without_writing() {
        let mut conn = published_copy();
        let report =
            migrate_published_labels(&mut conn, MigrationDirection::Forward, true).expect("dry");
        assert!(report.dry_run);
        assert_eq!(report.total_rewritten, 7);
        assert_eq!(
            distribution(&conn, "chunks")[0],
            (Some("local-only".to_string()), 1)
        );
    }

    #[test]
    fn unknown_spelling_aborts_with_no_writes() {
        let mut conn = published_copy();
        conn.execute(
            "INSERT INTO chunks (message_id, sensitivity) VALUES ('mX', 'secret')",
            [],
        )
        .expect("plant tier word");
        let err = migrate_published_labels(&mut conn, MigrationDirection::Forward, false)
            .expect_err("must refuse");
        assert!(err.to_string().contains("secret"), "error names it: {err}");
        // Nothing was rewritten.
        assert_eq!(
            distribution(&conn, "chunks"),
            vec![
                (Some("local-only".to_string()), 1),
                (Some("personal".to_string()), 2),
                (Some("public".to_string()), 1),
                (Some("secret".to_string()), 1),
                (Some("secret-bearing".to_string()), 1),
                (Some("shareable".to_string()), 1),
            ]
        );
    }

    #[test]
    fn tables_without_the_label_column_are_skipped() {
        let mut conn = Connection::open_in_memory().expect("memory db");
        conn.execute_batch(
            "CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL, \
                 sensitivity TEXT NOT NULL);
             CREATE TABLE session_labels (session_id TEXT PRIMARY KEY, kind TEXT);
             INSERT INTO chunks (message_id, sensitivity) VALUES ('m1', 'personal');
             INSERT INTO session_labels (session_id, kind) VALUES ('s1', 'chat');",
        )
        .expect("fixture");
        let report =
            migrate_published_labels(&mut conn, MigrationDirection::Forward, false).expect("run");
        assert_eq!(report.tables.len(), 1);
        assert_eq!(report.tables[0].table, "chunks");
        assert_eq!(report.total_rewritten, 1);
    }

    #[test]
    fn database_without_label_tables_is_a_fatal_error() {
        let mut conn = Connection::open_in_memory().expect("memory db");
        conn.execute_batch("CREATE TABLE other (id INTEGER PRIMARY KEY);")
            .expect("fixture");
        let err = migrate_published_labels(&mut conn, MigrationDirection::Forward, false)
            .expect_err("must refuse");
        assert!(matches!(err, Error::Fatal(_)), "got: {err:?}");
    }
}
