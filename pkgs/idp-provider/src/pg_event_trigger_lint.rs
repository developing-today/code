//! PostgreSQL event-trigger migration-safety checklist
//! (code#25253).
//!
//! Event triggers are the sharpest tool in a migration's kit:
//! they fire on `login`, at `ddl_command_end`, and at `sql_drop`,
//! in every session, with no per-statement opt-out. A migration
//! that installs them unsafely can lock out logins, break DDL on
//! a standby promotion path, or make a bad deployment unrecoverable
//! without surgery. The checklist this harness enforces:
//!
//! 1. **Coverage.** The trigger set under review actually
//!    installs all three events the programme relies on —
//!    `login`, `ddl_command_end`, and `sql_drop`. A missing event
//!    is a gap in the audit trail, not a style nit.
//! 2. **Standby read-only guard.** Every trigger function must
//!    refuse to do its work while the server is a standby:
//!    `pg_is_in_recovery()` is true there, DDL-side bookkeeping
//!    writes would fail (the standby is read-only), and a login
//!    trigger that errors on a standby blocks connections the
//!    moment it is promoted. The accepted guard shapes are a
//!    negated test (`NOT pg_is_in_recovery()`, `pg_is_in_recovery()
//!    = false`, …) or an early return under a positive test
//!    (`IF pg_is_in_recovery() THEN RETURN …`).
//! 3. **`sql_drop` bookkeeping.** A `sql_drop` trigger function
//!    must read what was dropped via
//!    `pg_event_trigger_dropped_objects()` — that is the only
//!    supported source for the dropped-object list in that event.
//! 4. **Recovery drill.** The migration bundle must carry a
//!    recovery path that disables event triggers
//!    (`SET event_triggers = false` — the session-level GUC that
//!    suppresses `ddl_command_end` / `sql_drop` triggers so an
//!    operator can repair or remove a broken trigger). Without
//!    it, a malfunctioning trigger is a one-way door.
//!
//! The module is deliberately transport-free: trigger definitions
//! arrive as values (name, event, function body), so the
//! checklist runs in the crate's normal test path with no live
//! database.

/// The event a trigger fires on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventKind {
    /// `login` — fires when a session connects (requires the
    /// function to be security-definer-safe and fast; this
    /// checklist only requires the standby guard).
    Login,
    /// `ddl_command_end` — fires after a DDL command completes.
    DdlCommandEnd,
    /// `sql_drop` — fires before the objects a DROP removes
    /// disappear.
    SqlDrop,
}

impl EventKind {
    /// The event's name in `CREATE EVENT TRIGGER` syntax.
    pub fn as_sql(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::DdlCommandEnd => "ddl_command_end",
            Self::SqlDrop => "sql_drop",
        }
    }

    /// Every event the checklist requires coverage of, in
    /// checklist order.
    pub const ALL: [EventKind; 3] = [Self::Login, Self::DdlCommandEnd, Self::SqlDrop];
}

/// One event-trigger definition under review.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TriggerDef {
    /// The trigger's name (`CREATE EVENT TRIGGER <name> …`).
    pub name: String,
    /// The event it fires on.
    pub event: EventKind,
    /// The trigger function's body (SQL / PL/pgSQL source), as
    /// installed by the migration.
    pub function_body: String,
}

/// The migration bundle under review: its event triggers plus
/// the recovery-drill SQL the bundle ships (the statements an
/// operator runs to repair the installation), if any.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bundle {
    pub triggers: Vec<TriggerDef>,
    /// Recovery-drill statements shipped with the bundle; the
    /// drill passes when one of them sets `event_triggers` to
    /// `false` (check 4).
    pub recovery_sql: Vec<String>,
}

/// One way a bundle fails the checklist.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// No trigger fires on this required event (check 1).
    MissingEvent(EventKind),
    /// A trigger function has no standby read-only guard
    /// (check 2); carries the trigger name.
    MissingStandbyGuard(String),
    /// A `sql_drop` trigger function never calls
    /// `pg_event_trigger_dropped_objects()` (check 3); carries
    /// the trigger name.
    SqlDropWithoutDroppedObjects(String),
    /// No recovery statement disables event triggers
    /// (check 4).
    MissingRecoveryDrill,
}

/// Normalise SQL for the checklist's textual probes: lower-case,
/// with every whitespace run collapsed to one space. (String
/// literals are not distinguished — the probes look for function
/// names and guard shapes, and a body that merely *mentions* the
/// guard in a literal without executing it is a review finding
/// beyond this harness's scope.)
fn normalise(sql: &str) -> String {
    sql.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Check 2's guard test: does this function body refuse work on
/// a standby?
fn has_standby_guard(body: &str) -> bool {
    let body = normalise(body);
    if !body.contains("pg_is_in_recovery()") {
        return false;
    }
    // Negated shapes: `not pg_is_in_recovery()`,
    // `pg_is_in_recovery() = false`, `pg_is_in_recovery() is false`,
    // `pg_is_in_recovery() <> true`, …
    let negated = body.contains("not pg_is_in_recovery()")
        || body.contains("pg_is_in_recovery() = false")
        || body.contains("pg_is_in_recovery() is false")
        || body.contains("pg_is_in_recovery() <> true")
        || body.contains("pg_is_in_recovery() != true");
    if negated {
        return true;
    }
    // Early-return shape: `if pg_is_in_recovery() then return`.
    if let Some(idx) = body.find("if pg_is_in_recovery() then") {
        let after = &body[idx..];
        if after.contains("return") {
            return true;
        }
    }
    false
}

/// Check 4's drill test: does this statement disable event
/// triggers?
fn disables_event_triggers(sql: &str) -> bool {
    let sql = normalise(sql);
    sql.contains("event_triggers")
        && (sql.contains("event_triggers = false")
            || sql.contains("event_triggers = off")
            || sql.contains("event_triggers to false")
            || sql.contains("event_triggers to off"))
}

/// Run the migration-safety checklist over a bundle. Returns
/// every problem found, in checklist order (coverage, then
/// per-trigger guards and `sql_drop` bookkeeping in bundle
/// order, then the recovery drill).
pub fn check(bundle: &Bundle) -> Vec<Problem> {
    let mut problems = Vec::new();
    // Check 1: coverage of the three required events.
    for event in EventKind::ALL {
        if !bundle.triggers.iter().any(|t| t.event == event) {
            problems.push(Problem::MissingEvent(event));
        }
    }
    // Checks 2 and 3: per-trigger guards and bookkeeping.
    for trigger in &bundle.triggers {
        if !has_standby_guard(&trigger.function_body) {
            problems.push(Problem::MissingStandbyGuard(trigger.name.clone()));
        }
        if trigger.event == EventKind::SqlDrop
            && !normalise(&trigger.function_body).contains("pg_event_trigger_dropped_objects()")
        {
            problems.push(Problem::SqlDropWithoutDroppedObjects(trigger.name.clone()));
        }
    }
    // Check 4: the recovery drill.
    if !bundle
        .recovery_sql
        .iter()
        .any(|sql| disables_event_triggers(sql))
    {
        problems.push(Problem::MissingRecoveryDrill);
    }
    problems
}
