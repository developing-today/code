//! PostgreSQL migration linter (issue #24903).
//!
//! Oracles: PostgreSQL explicit locking — DDL such as `ALTER TABLE`
//! takes an `ACCESS EXCLUSIVE` lock and queues behind (and blocks)
//! every other access to the table, so a migration transaction must
//! first bound that wait with `SET LOCAL lock_timeout` (a bounded,
//! non-zero value) and fail fast instead of wedging the table.
//! `CREATE INDEX` on an existing table likewise takes a
//! `SHARE` lock that blocks writes for the whole build; the
//! non-blocking form is `CREATE INDEX CONCURRENTLY`. And a `CHECK`
//! or foreign-key constraint added to a populated table scans and
//! locks it unless it is added `NOT VALID` and validated afterwards
//! with `VALIDATE CONSTRAINT`, which only takes a weaker lock.
//!
//! The lint works on migration SQL text with a deliberately small
//! statement reader (split on `;`, strip `--` / `/* */` comments) so
//! it can run in CI over every migration without a SQL parser
//! dependency, and be tested in the crate's normal test path.
//!
//! Transaction model: `BEGIN` opens a transaction and `COMMIT` /
//! `ROLLBACK` closes it; the lock-timeout sighting resets at both.
//! Statements outside an explicit transaction are treated as one
//! implicit transaction spanning the file (the way migration
//! runners wrap a file), so a leading `SET LOCAL` covers them.

/// One linter rule a migration can violate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MigrationRule {
    /// DDL ran in a transaction with no prior bounded
    /// `SET LOCAL lock_timeout`.
    MissingLockTimeout,
    /// Plain `CREATE INDEX` on a table that already exists (not
    /// created earlier in the same migration): use `CONCURRENTLY`.
    PlainCreateIndex,
    /// A `CHECK` constraint was added without `NOT VALID`.
    CheckWithoutNotValid,
    /// A foreign key was added without `NOT VALID`.
    ForeignKeyWithoutNotValid,
    /// A constraint was added `NOT VALID` but no later
    /// `VALIDATE CONSTRAINT` completes the pattern.
    MissingValidateConstraint,
}

/// A single violation: the rule, the 0-based index of the offending
/// statement within the migration, and a short excerpt of it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationFinding {
    pub rule: MigrationRule,
    pub statement_index: usize,
    pub excerpt: String,
}

fn strip_comments(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '-' && chars.peek() == Some(&'-') {
            for c2 in chars.by_ref() {
                if c2 == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut prev = '\0';
            for c2 in chars.by_ref() {
                if prev == '*' && c2 == '/' {
                    break;
                }
                prev = c2;
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Split SQL into normalized statements: upper-cased, whitespace
/// collapsed, comments stripped, empty statements dropped.
fn statements(sql: &str) -> Vec<String> {
    strip_comments(sql)
        .split(';')
        .map(|s| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_uppercase()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// A `SET LOCAL lock_timeout` value counts only when bounded:
/// `'0'`, `0`, and `'DISABLED'` all mean "wait forever" in
/// PostgreSQL, so they do not satisfy the rule.
fn bounded_lock_timeout(stmt: &str) -> bool {
    if !stmt.starts_with("SET LOCAL LOCK_TIMEOUT") {
        return false;
    }
    let value = stmt
        .trim_start_matches("SET LOCAL LOCK_TIMEOUT")
        .trim()
        .trim_start_matches('=')
        .trim()
        .trim_start_matches("TO ")
        .trim()
        .trim_matches('\'')
        .trim();
    !value.is_empty() && value != "0" && value != "DISABLED" && !value.starts_with('-')
}

fn is_ddl(stmt: &str) -> bool {
    stmt.starts_with("ALTER TABLE")
        || stmt.starts_with("ALTER INDEX")
        || stmt.starts_with("ALTER TYPE")
        || stmt.starts_with("DROP TABLE")
        || stmt.starts_with("DROP INDEX")
        || stmt.starts_with("CREATE INDEX")
        || stmt.starts_with("CREATE UNIQUE INDEX")
}

/// Table named by `CREATE TABLE [IF NOT EXISTS] <name> ...`.
fn created_table(stmt: &str) -> Option<String> {
    let rest = stmt.strip_prefix("CREATE TABLE ")?;
    let rest = rest.strip_prefix("IF NOT EXISTS ").unwrap_or(rest);
    let name = rest.split(|c| c == ' ' || c == '(').next()?.trim();
    Some(name.rsplit('.').next().unwrap_or(name).to_string())
}

/// Table a `CREATE [UNIQUE] INDEX ... ON <name>` builds on:
/// the token after `ON`.
fn index_target(stmt: &str) -> Option<String> {
    let words: Vec<&str> = stmt.split(' ').collect();
    let on = words.iter().position(|w| *w == "ON")?;
    let name = words.get(on + 1)?.split('(').next()?;
    Some(name.rsplit('.').next().unwrap_or(name).to_string())
}

/// Lint one migration file's SQL text.
pub fn lint_migration(sql: &str) -> Vec<MigrationFinding> {
    let stmts = statements(sql);
    let mut findings = Vec::new();
    let mut lock_timeout_seen = false;
    let mut new_tables: Vec<String> = Vec::new();
    // Statement indices of NOT VALID additions awaiting validation.
    let mut unvalidated: Vec<usize> = Vec::new();

    let push = |findings: &mut Vec<MigrationFinding>, rule, idx: usize, stmt: &str| {
        findings.push(MigrationFinding {
            rule,
            statement_index: idx,
            excerpt: stmt.chars().take(80).collect(),
        });
    };

    for (idx, stmt) in stmts.iter().enumerate() {
        if stmt == "BEGIN" || stmt.starts_with("BEGIN ") {
            lock_timeout_seen = false;
            continue;
        }
        if stmt == "COMMIT" || stmt == "ROLLBACK" {
            lock_timeout_seen = false;
            continue;
        }
        if bounded_lock_timeout(stmt) {
            lock_timeout_seen = true;
            continue;
        }
        if let Some(t) = created_table(stmt) {
            new_tables.push(t);
        }
        if is_ddl(stmt) && !lock_timeout_seen {
            push(&mut findings, MigrationRule::MissingLockTimeout, idx, stmt);
        }
        let plain_create_index = (stmt.starts_with("CREATE INDEX")
            || stmt.starts_with("CREATE UNIQUE INDEX"))
            && !stmt.contains(" CONCURRENTLY");
        if plain_create_index {
            if let Some(target) = index_target(stmt) {
                if !new_tables.contains(&target) {
                    push(&mut findings, MigrationRule::PlainCreateIndex, idx, stmt);
                }
            }
        }
        if stmt.starts_with("ALTER TABLE") {
            let adds_check = stmt.contains("ADD CHECK")
                || (stmt.contains("ADD CONSTRAINT") && stmt.contains(" CHECK"));
            let adds_fk = stmt.contains("FOREIGN KEY")
                || (stmt.contains("ADD CONSTRAINT") && stmt.contains(" REFERENCES"));
            let not_valid = stmt.contains("NOT VALID");
            if adds_check && !not_valid {
                push(
                    &mut findings,
                    MigrationRule::CheckWithoutNotValid,
                    idx,
                    stmt,
                );
            }
            if adds_fk && !not_valid {
                push(
                    &mut findings,
                    MigrationRule::ForeignKeyWithoutNotValid,
                    idx,
                    stmt,
                );
            }
            if (adds_check || adds_fk) && not_valid {
                unvalidated.push(idx);
            }
            if stmt.contains("VALIDATE CONSTRAINT") {
                unvalidated.clear();
            }
        }
    }
    for idx in unvalidated {
        push(
            &mut findings,
            MigrationRule::MissingValidateConstraint,
            idx,
            &stmts[idx],
        );
    }
    findings
}
