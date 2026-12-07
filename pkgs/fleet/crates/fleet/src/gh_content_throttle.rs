//! The shared content throttle gate for `fleet gh` content
//! creation (developing-today/code#18375 + the #2227 remainder
//! slice: the other write shapes and breaker recording).
//!
//! `fleet gh issue comment` is the highest-volume content write the
//! fleet makes, and until #18375 it reached GitHub without passing
//! the pacing throttle that `gh-post` goes through: it wrote the
//! shared content ledger (`gh_content_ledger`) but never asked the
//! throttle for a slot. #18375 gave every issue-comment shape the
//! gate; this slice extends the same gate to every content-creation
//! shape the ledger classifies — issue and PR creation, PR
//! comments, review submits, releases, gists, and the `api` POST
//! routes that create those same objects — and records
//! rate-limit-class failures into the shared circuit breaker (the
//! reference's `record_failure` / `record_success`), which #18375
//! explicitly left to a later slice.
//!
//! The contract is the Python reference
//! (`pkgs/gh-fleet/content-throttle/content_throttle.py`), and both
//! writers share one state file
//! (`~/.local/state/fleet/content-throttle.sqlite`, override with
//! `CONTENT_THROTTLE_PATH`) with an identical schema:
//!
//! - A slot is reserved (`waiting`) BEFORE the GitHub request and
//!   granted (`inflight`) once the budgets allow it; it is released
//!   (`done`, `released: <outcome>`) once the result is known.
//! - Budgets are the reference's spec values: >= 1 s spacing, <= 8
//!   in flight, 45/minute and 300/hour account-wide with 75/hour
//!   held for priority work, and a per-lane 50/hour share with idle
//!   share reclaimable. Creations are counted from the shared
//!   content ledger, each row at its second plus one (the
//!   reference's conservative reading).
//! - WARN mode (the default, and the rollout state) grants at once
//!   and appends what it would have waited to
//!   `content-throttle-warn.jsonl` with the reference's keys. It
//!   never sleeps.
//! - ENFORCE mode sleeps in steps of at most 5 s until the budgets
//!   allow, and refuses visibly (exit 6) once the wait has run past
//!   the maximum (default 1800 s, `CONTENT_THROTTLE_MAX_WAIT`).
//! - An open circuit refuses (exit 7) in both modes, before any
//!   request. The breaker is live in both modes (it reacts to
//!   GitHub's own refusals, not to the pacing budgets): a gated
//!   call the rotation classifies as rate-limited releases its
//!   slot as `rate_limited` and records a failure; five
//!   consecutive failures open the circuit for 15 minutes and
//!   append the reference's alert record to
//!   `content-throttle-alerts.jsonl`. A created call records a
//!   success, resetting the consecutive count. The rotation path
//!   classifies from the final attempt's captured output; the
//!   `--raw` path inherits stderr, so raw calls can record
//!   successes but never failures — the same capture limit the
//!   ledger's raw outcomes already carry.
//! - Any state or ledger failure refuses (exit 5): never an
//!   unthrottled create.
//!
//! No shape is ever `bulk` and `fleet gh` never asks for priority,
//! as in the reference's `create_comment` called without
//! `--priority`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::gh_content_ledger;

/// Env override for the throttle state file (the reference's name).
pub const STATE_PATH_ENV: &str = "CONTENT_THROTTLE_PATH";
/// Env override for the mode (the reference's name): `warn` or
/// `enforce`; anything else falls through to the stored mode.
pub const MODE_ENV: &str = "CONTENT_THROTTLE_MODE";
/// Env override for the ENFORCE maximum wait, in seconds.
pub const MAX_WAIT_ENV: &str = "CONTENT_THROTTLE_MAX_WAIT";

/// Exit code for an ENFORCE refusal (the reference's exit 6).
pub const EXIT_REFUSED: i32 = 6;
/// Exit code for an open circuit (the reference's exit 7).
pub const EXIT_CIRCUIT_OPEN: i32 = 7;
/// Exit code for a throttle or ledger failure (the reference's
/// exit 5, and `fleet gh`'s ledger refusal).
pub const EXIT_INFRA: i32 = 5;

// Spec values, carried intact from the reference.
const PER_MINUTE: usize = 45;
const PER_HOUR: usize = 300;
const SPACING_SECONDS: f64 = 1.0;
const MAX_IN_FLIGHT: usize = 8;
const LANE_PER_HOUR: usize = 50;
const BREAKAGE_RESERVE_PER_HOUR: usize = 75;
const IN_FLIGHT_EXPIRY_SECONDS: f64 = 180.0;
const WAITING_EXPIRY_SECONDS: f64 = 1800.0;
const DEFAULT_MAX_WAIT_SECONDS: f64 = 1800.0;
const MAX_SLEEP_STEP_SECONDS: f64 = 5.0;
/// Consecutive rate-limit failures that open the circuit, and how
/// long it stays open (the reference's BREAKER_FAILURES /
/// BREAKER_OPEN_SECONDS).
const BREAKER_FAILURES: i64 = 5;
const BREAKER_OPEN_SECONDS: f64 = 900.0;

/// The reference's schema, byte for byte, so both writers share one
/// state file.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS slots(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job TEXT NOT NULL,
  kind TEXT NOT NULL,
  repo TEXT,
  priority INTEGER NOT NULL DEFAULT 0,
  bulk INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL,
  created_epoch REAL NOT NULL,
  grant_epoch REAL,
  release_epoch REAL,
  detail TEXT
);
CREATE INDEX IF NOT EXISTS slots_state ON slots(state);
";

/// The throttle's mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Warn,
    Enforce,
}

impl Mode {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "warn" => Some(Self::Warn),
            "enforce" => Some(Self::Enforce),
            _ => None,
        }
    }
}

/// Where the gate keeps its state and how long it may wait.
#[derive(Debug, Clone)]
pub struct Settings {
    pub state_path: PathBuf,
    pub ledger_path: PathBuf,
    pub job: String,
    pub max_wait: f64,
    /// The `CONTENT_THROTTLE_MODE` override; none reads the stored
    /// mode.
    pub mode: Option<Mode>,
}

impl Settings {
    /// The settings `fleet gh` runs with: the reference's paths and
    /// env overrides, and the ledger writer's job.
    pub fn from_env() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let state_path = std::env::var(STATE_PATH_ENV)
            .ok()
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(home).join(".local/state/fleet/content-throttle.sqlite")
            });
        let job = std::env::var(gh_content_ledger::LEDGER_JOB_ENV)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "fleet-gh".to_string());
        let max_wait = std::env::var(MAX_WAIT_ENV)
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(DEFAULT_MAX_WAIT_SECONDS);
        let mode = std::env::var(MODE_ENV).ok().and_then(|v| Mode::parse(&v));
        Self {
            state_path,
            ledger_path: gh_content_ledger::ledger_path(),
            job,
            max_wait,
            mode,
        }
    }

    fn warn_log_path(&self) -> PathBuf {
        sibling(&self.state_path, "content-throttle-warn.jsonl")
    }

    fn alerts_log_path(&self) -> PathBuf {
        sibling(&self.state_path, "content-throttle-alerts.jsonl")
    }
}

fn sibling(path: &Path, name: &str) -> PathBuf {
    path.parent()
        .map(|parent| parent.join(name))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// The time source the gate waits on; tests drive a fake one.
pub trait Clock {
    fn now(&self) -> f64;
    fn sleep(&mut self, seconds: f64);
}

/// Wall-clock time and real sleeps.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }

    fn sleep(&mut self, seconds: f64) {
        if seconds > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
        }
    }
}

/// Why the gate refused; nothing was sent to GitHub.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// The state file or the ledger failed (exit 5).
    Infra(String),
    /// ENFORCE ran past the maximum wait (exit 6).
    Refused { constraint: String, wait: f64 },
    /// The circuit breaker is open (exit 7).
    CircuitOpen { open_until: f64, failures: i64 },
}

impl Refusal {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Infra(_) => EXIT_INFRA,
            Self::Refused { .. } => EXIT_REFUSED,
            Self::CircuitOpen { .. } => EXIT_CIRCUIT_OPEN,
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Infra(e) => write!(
                f,
                "content-throttle unavailable ({e}); refusing to post unthrottled (code#18375)"
            ),
            Self::Refused { constraint, wait } => write!(
                f,
                "throttle: refused — constraint {constraint} would need a {wait:.0}s wait \
                 (over the max wait); nothing was filed. Retry later or raise the max wait."
            ),
            Self::CircuitOpen {
                open_until,
                failures,
            } => write!(
                f,
                "content-throttle: circuit open after {failures} consecutive rate-limit \
                 failures; content creation stopped until {}. Park the calling task with \
                 this brief and resume after that time.",
                iso(*open_until)
            ),
        }
    }
}

fn iso(epoch: f64) -> String {
    crate::gh_metadata::rfc3339(epoch.floor() as i64)
}

fn infra(e: impl std::fmt::Display) -> Refusal {
    Refusal::Infra(e.to_string())
}

/// The `(repo, kind)` of a call this gate meters — any
/// content-creation shape the ledger classifies, in any of
/// `fleet gh`'s forms — or None for every other call. The kind is
/// the ledger's kind string, which is the reference's vocabulary.
/// `api` POSTs classify as the ledger's catch-all `Other`; they
/// are gated only when their endpoint is one of the creation
/// routes below, so in-place POSTs (labels, assignees, …) stay
/// ledger-only, exactly as before this slice.
pub fn target(args: &[String]) -> Option<(String, &'static str)> {
    let classified = gh_content_ledger::classify(args)?;
    if classified.kind != gh_content_ledger::CreateKind::Other {
        return Some((classified.repo, classified.kind.as_ledger_kind()));
    }
    let endpoint = gh_content_ledger::api_post_endpoint(args)?;
    let kind = api_create_kind(&endpoint)?;
    Some((classified.repo, kind))
}

/// The creation kind of a REST POST endpoint, or None when the
/// endpoint is not a content-creation route. Mirrors the verb
/// shapes `classify` names: `repos/{o}/{r}/issues` files an issue,
/// `.../issues/{n}/comments` an issue comment, `.../pulls` a PR,
/// `.../pulls/{n}/comments` a PR comment, `.../pulls/{n}/reviews`
/// a review, `.../releases` a release, and `gists` a gist.
fn api_create_kind(endpoint: &str) -> Option<&'static str> {
    let path = endpoint.split('?').next().unwrap_or(endpoint);
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match segs.as_slice() {
        ["gists"] => Some("gist"),
        ["repos", o, r, "issues"] if !o.is_empty() && !r.is_empty() => Some("issue"),
        ["repos", o, r, "issues", n, "comments"]
            if !o.is_empty() && !r.is_empty() && is_number(n) =>
        {
            Some("issue_comment")
        }
        ["repos", o, r, "pulls"] if !o.is_empty() && !r.is_empty() => Some("pr"),
        ["repos", o, r, "pulls", n, "comments"]
            if !o.is_empty() && !r.is_empty() && is_number(n) =>
        {
            Some("pr_comment")
        }
        ["repos", o, r, "pulls", n, "reviews"]
            if !o.is_empty() && !r.is_empty() && is_number(n) =>
        {
            Some("review")
        }
        ["repos", o, r, "releases"] if !o.is_empty() && !r.is_empty() => Some("release"),
        _ => None,
    }
}

/// A granted slot. Released with the call's outcome; a slot dropped
/// without a release (an early return) is released as `failed`.
pub struct Slot {
    state_path: PathBuf,
    id: i64,
    released: bool,
}

impl Slot {
    /// Mark the slot done with `outcome` (`created` | `failed` |
    /// `rate_limited`), as the reference's `release` does.
    pub fn release(mut self, outcome: &str, now: f64) -> Result<(), String> {
        self.released = true;
        release_slot(&self.state_path, self.id, outcome, now)
    }

    pub fn id(&self) -> i64 {
        self.id
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if !self.released {
            let _ = release_slot(&self.state_path, self.id, "failed", SystemClock.now());
        }
    }
}

fn release_slot(path: &Path, id: i64, outcome: &str, now: f64) -> Result<(), String> {
    let conn = open_state(path).map_err(|e| e.to_string())?;
    txn(&conn, || {
        let n = conn.execute(
            "UPDATE slots SET state='done', release_epoch=?, detail=? \
             WHERE id=? AND state='inflight'",
            rusqlite::params![now, format!("released: {outcome}"), id],
        )?;
        Ok(n)
    })
    .map_err(|e| e.to_string())
    .and_then(|n| {
        if n == 1 {
            Ok(())
        } else {
            Err(format!("no in-flight slot {id} to release"))
        }
    })
}

fn open_state(path: &Path) -> Result<rusqlite::Connection, Refusal> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| infra(format!("cannot create {}: {e}", parent.display())))?;
        }
    }
    let conn = rusqlite::Connection::open(path).map_err(|e| {
        infra(format!(
            "cannot open throttle state {}: {e}",
            path.display()
        ))
    })?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=30000;")
        .and_then(|()| conn.execute_batch(SCHEMA))
        .map_err(|e| {
            infra(format!(
                "cannot open throttle state {}: {e}",
                path.display()
            ))
        })?;
    Ok(conn)
}

fn txn<T>(
    conn: &rusqlite::Connection,
    op: impl FnOnce() -> Result<T, rusqlite::Error>,
) -> Result<T, Refusal> {
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(|e| infra(format!("throttle state write failed: {e}")))?;
    match op() {
        Ok(out) => {
            conn.execute_batch("COMMIT")
                .map_err(|e| infra(format!("throttle state write failed: {e}")))?;
            Ok(out)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(infra(format!("throttle state write failed: {e}")))
        }
    }
}

fn meta_get(conn: &rusqlite::Connection, key: &str) -> Result<Option<String>, rusqlite::Error> {
    use rusqlite::OptionalExtension;
    conn.query_row("SELECT value FROM meta WHERE key=?", [key], |row| {
        row.get(0)
    })
    .optional()
}

fn meta_set(conn: &rusqlite::Connection, key: &str, value: &str) -> Result<(), rusqlite::Error> {
    conn.execute(
        "INSERT INTO meta(key, value) VALUES(?,?) \
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [key, value],
    )
    .map(|_| ())
}

fn meta_f64(conn: &rusqlite::Connection, key: &str) -> Result<f64, rusqlite::Error> {
    Ok(meta_get(conn, key)?
        .and_then(|v| v.trim().parse::<f64>().ok())
        .unwrap_or(0.0))
}

/// A float the way the reference's `str(float)` stores it, so a
/// value one writer stores parses in the other.
fn store_f64(value: f64) -> String {
    let text = format!("{value}");
    if text.contains('.') || text.contains('e') || text.contains("inf") || text.contains("NaN") {
        text
    } else {
        format!("{text}.0")
    }
}

fn init_meta(conn: &rusqlite::Connection, now: f64) -> Result<(), Refusal> {
    txn(conn, || {
        if meta_get(conn, "mode")?.is_none() {
            meta_set(conn, "mode", "warn")?;
        }
        if meta_get(conn, "warn_since")?.is_none() {
            meta_set(conn, "warn_since", &iso(now))?;
        }
        for key in [
            "consecutive_failures",
            "circuit_open_until",
            "last_grant_epoch",
            "last_failure_epoch",
        ] {
            if meta_get(conn, key)?.is_none() {
                meta_set(conn, key, "0")?;
            }
        }
        Ok(())
    })
}

fn mode(conn: &rusqlite::Connection, settings: &Settings) -> Mode {
    settings.mode.unwrap_or_else(|| {
        meta_get(conn, "mode")
            .ok()
            .flatten()
            .and_then(|m| Mode::parse(&m))
            .unwrap_or(Mode::Warn)
    })
}

/// Refuse if the breaker is open; reset it once its stop has been
/// served (the reference's `circuit_state`).
fn check_circuit(conn: &rusqlite::Connection, now: f64) -> Result<(), Refusal> {
    let read = || -> Result<(f64, i64), rusqlite::Error> {
        let open_until = meta_f64(conn, "circuit_open_until")?;
        let failures = meta_get(conn, "consecutive_failures")?
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(0);
        Ok((open_until, failures))
    };
    let (open_until, failures) = read().map_err(infra)?;
    if open_until > 0.0 && now >= open_until {
        txn(conn, || {
            meta_set(conn, "circuit_open_until", "0")?;
            meta_set(conn, "consecutive_failures", "0")
        })?;
        return Ok(());
    }
    if open_until > 0.0 && now < open_until {
        return Err(Refusal::CircuitOpen {
            open_until,
            failures,
        });
    }
    Ok(())
}

fn prune_slots(conn: &rusqlite::Connection, now: f64) -> Result<(), Refusal> {
    txn(conn, || {
        conn.execute(
            "UPDATE slots SET state='expired' WHERE state='inflight' AND grant_epoch < ?",
            [now - IN_FLIGHT_EXPIRY_SECONDS],
        )?;
        conn.execute(
            "UPDATE slots SET state='expired' WHERE state='waiting' AND created_epoch < ?",
            [now - WAITING_EXPIRY_SECONDS],
        )?;
        conn.execute(
            "DELETE FROM slots WHERE state IN ('done','expired') AND created_epoch < ?",
            [now - 7200.0],
        )?;
        Ok(())
    })
}

/// `(epoch + 1, job)` for every ledger creation inside the window:
/// rows `reserved` | `created` | `verified_existing`, counted at
/// their second plus one so a creation never leaves a window early.
fn ledger_creations(
    ledger: &rusqlite::Connection,
    window: f64,
    now: f64,
) -> Result<Vec<(f64, String)>, Refusal> {
    let cutoff = iso(now - window - 2.0);
    let mut stmt = ledger
        .prepare(
            "SELECT ts_utc, CAST(strftime('%s', ts_utc) AS REAL), job FROM events \
             WHERE ts_utc>=? AND outcome IN ('reserved','created','verified_existing')",
        )
        .map_err(|e| infra(format!("ledger read failed: {e}")))?;
    let rows = stmt
        .query_map([cutoff], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<f64>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| infra(format!("ledger read failed: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let (ts, epoch, job) = row.map_err(|e| infra(format!("ledger read failed: {e}")))?;
        let epoch =
            epoch.ok_or_else(|| infra(format!("ledger read failed: bad timestamp {ts:?}")))?;
        out.push((epoch + 1.0, job));
    }
    Ok(out)
}

/// Seconds until a windowed cap frees a slot: the cap-th newest
/// creation must age out, or, when waiting slots are what push the
/// count over the cap, a short re-plan wait.
fn window_wait(epochs_sorted: &[f64], cap: usize, window: f64, now: f64) -> f64 {
    if cap > 0 && epochs_sorted.len() >= cap {
        epochs_sorted[epochs_sorted.len() - cap] + window - now
    } else {
        30.0
    }
}

/// `(wait, binding constraint)` for granting slot `slot_id` now —
/// the reference's `_plan` for a non-priority, non-bulk slot.
fn plan(
    conn: &rusqlite::Connection,
    ledger: &rusqlite::Connection,
    slot_id: i64,
    job: &str,
    now: f64,
) -> Result<(f64, &'static str), Refusal> {
    let mut waits: Vec<(&'static str, f64)> = vec![("none", 0.0)];
    let last_grant = meta_f64(conn, "last_grant_epoch").map_err(infra)?;
    if last_grant != 0.0 {
        waits.push(("spacing", (last_grant + SPACING_SECONDS - now).max(0.0)));
    }
    let inflight: Vec<f64> = {
        let mut stmt = conn
            .prepare("SELECT grant_epoch FROM slots WHERE state='inflight' AND id != ?")
            .map_err(infra)?;
        let rows = stmt
            .query_map([slot_id], |row| row.get::<_, Option<f64>>(0))
            .map_err(infra)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(infra)?.unwrap_or(0.0));
        }
        v
    };
    if inflight.len() >= MAX_IN_FLIGHT {
        let oldest = inflight.iter().copied().fold(f64::INFINITY, f64::min);
        waits.push(("inflight_cap", oldest + IN_FLIGHT_EXPIRY_SECONDS - now));
    }
    let waiting: usize = conn
        .query_row(
            "SELECT COUNT(*) FROM slots WHERE state='waiting' AND id != ?",
            [slot_id],
            |row| row.get::<_, i64>(0),
        )
        .map_err(infra)?
        .try_into()
        .unwrap_or(0);
    let creations_min = ledger_creations(ledger, 60.0, now)?;
    let creations_hour = ledger_creations(ledger, 3600.0, now)?;
    let sorted = |it: &mut dyn Iterator<Item = f64>| {
        let mut v: Vec<f64> = it.collect();
        v.sort_by(f64::total_cmp);
        v
    };
    if creations_min.len() + waiting >= PER_MINUTE {
        let epochs = sorted(&mut creations_min.iter().map(|(e, _)| *e));
        waits.push((
            "account_minute",
            window_wait(&epochs, PER_MINUTE, 60.0, now),
        ));
    }
    let account_cap = PER_HOUR - BREAKAGE_RESERVE_PER_HOUR;
    if creations_hour.len() + waiting >= account_cap {
        let epochs = sorted(&mut creations_hour.iter().map(|(e, _)| *e));
        waits.push((
            "account_hour_reserve",
            window_wait(&epochs, account_cap, 3600.0, now),
        ));
    }
    // Per-lane share with idle-share reclaim: this lane may use its
    // 50 plus every other lane's unused share of its 50.
    let lane_used = creations_hour.iter().filter(|(_, j)| j == job).count();
    let mut others: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for (_, j) in creations_hour.iter().filter(|(_, j)| j != job) {
        *others.entry(j.as_str()).or_default() += 1;
    }
    let reclaim: usize = others
        .values()
        .map(|n| LANE_PER_HOUR.saturating_sub(*n))
        .sum();
    let lane_cap = LANE_PER_HOUR + reclaim;
    if lane_used + waiting >= lane_cap {
        let epochs = sorted(
            &mut creations_hour
                .iter()
                .filter(|(_, j)| j == job)
                .map(|(e, _)| *e),
        );
        waits.push(("lane_hour", window_wait(&epochs, lane_cap, 3600.0, now)));
    }
    // The first largest wait binds, as Python's max() over the
    // insertion-ordered dict picks it.
    let mut binding = waits[0];
    for w in &waits[1..] {
        if w.1 > binding.1 {
            binding = *w;
        }
    }
    Ok((binding.1.max(0.0), binding.0))
}

/// Reserve a slot for one content creation of `kind` in `repo` and
/// wait until it is granted, per the mode. Nothing is sent to
/// GitHub before this returns `Ok`.
pub fn acquire(
    settings: &Settings,
    clock: &mut dyn Clock,
    repo: &str,
    kind: &str,
) -> Result<Slot, Refusal> {
    let conn = open_state(&settings.state_path)?;
    let ledger = gh_content_ledger::open_ledger(&settings.ledger_path)
        .map_err(|e| infra(format!("ledger unavailable: {e}")))?;
    let now = clock.now();
    init_meta(&conn, now)?;
    prune_slots(&conn, now)?;
    check_circuit(&conn, now)?;
    let slot_id = txn(&conn, || {
        conn.execute(
            "INSERT INTO slots(job, kind, repo, priority, bulk, state, created_epoch) \
             VALUES(?,?,?,0,0,'waiting',?)",
            rusqlite::params![settings.job, kind, repo, now],
        )?;
        Ok(conn.last_insert_rowid())
    })?;
    let started = now;
    let outcome = wait_for_grant(
        &conn, &ledger, settings, clock, slot_id, repo, kind, started,
    );
    if let Err(refusal) = &outcome {
        if !matches!(refusal, Refusal::Infra(_)) {
            let at = clock.now();
            let _ = txn(&conn, || {
                conn.execute(
                    "UPDATE slots SET state='done', release_epoch=?, detail='not granted' \
                     WHERE id=?",
                    rusqlite::params![at, slot_id],
                )
            });
        }
    }
    outcome.map(|()| Slot {
        state_path: settings.state_path.clone(),
        id: slot_id,
        released: false,
    })
}

fn wait_for_grant(
    conn: &rusqlite::Connection,
    ledger: &rusqlite::Connection,
    settings: &Settings,
    clock: &mut dyn Clock,
    slot_id: i64,
    repo: &str,
    kind: &str,
    started: f64,
) -> Result<(), Refusal> {
    loop {
        let now = clock.now();
        check_circuit(conn, now)?;
        let (wait, binding) = plan(conn, ledger, slot_id, &settings.job, now)?;
        if wait <= 0.0 {
            return grant(conn, slot_id, now, None);
        }
        if mode(conn, settings) == Mode::Warn {
            append_warn(settings, now, repo, kind, wait, binding)?;
            let detail = format!("warn-only: would wait {wait:.1}s ({binding})");
            return grant(conn, slot_id, now, Some(&detail));
        }
        if now - started >= settings.max_wait {
            return Err(Refusal::Refused {
                constraint: binding.to_string(),
                wait,
            });
        }
        clock.sleep(wait.min(MAX_SLEEP_STEP_SECONDS));
    }
}

fn grant(
    conn: &rusqlite::Connection,
    slot_id: i64,
    now: f64,
    detail: Option<&str>,
) -> Result<(), Refusal> {
    txn(conn, || {
        conn.execute(
            "UPDATE slots SET state='inflight', grant_epoch=?, detail=COALESCE(?, detail) \
             WHERE id=?",
            rusqlite::params![now, detail, slot_id],
        )?;
        meta_set(conn, "last_grant_epoch", &store_f64(now))
    })
}

fn append_warn(
    settings: &Settings,
    now: f64,
    repo: &str,
    kind: &str,
    wait: f64,
    binding: &str,
) -> Result<(), Refusal> {
    use std::io::Write;
    let record = serde_json::json!({
        "ts": iso(now),
        "mode": "warn",
        "job": settings.job,
        "kind": kind,
        "repo": repo,
        "priority": false,
        "bulk": false,
        "would_wait_seconds": (wait * 1000.0).round() / 1000.0,
        "binding_constraint": binding,
    });
    let path = settings.warn_log_path();
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut f| writeln!(f, "{record}"))
        .map_err(|e| infra(format!("cannot write {}: {e}", path.display())))
}

/// Gate `args` when it is a content creation: `Ok(None)` for every
/// other call, a granted slot otherwise. `fleet gh` calls this
/// before the ledger reservation and before any GitHub request.
pub fn gate(args: &[String]) -> Result<Option<Slot>, Refusal> {
    gate_with(&Settings::from_env(), &mut SystemClock, args)
}

pub fn gate_with(
    settings: &Settings,
    clock: &mut dyn Clock,
    args: &[String],
) -> Result<Option<Slot>, Refusal> {
    match target(args) {
        Some((repo, kind)) => acquire(settings, clock, &repo, kind).map(Some),
        None => Ok(None),
    }
}

/// The outcome a finished call releases its slot with.
pub fn outcome_of(exit_code: i32) -> &'static str {
    if exit_code == 0 { "created" } else { "failed" }
}

/// The outcome of a finished call whose failure the caller could
/// classify: a rate-limited failure releases as `rate_limited`
/// (and feeds the breaker via `record_outcome`); anything else is
/// `outcome_of`.
pub fn outcome_of_failure(exit_code: i32, rate_limited: bool) -> &'static str {
    if exit_code != 0 && rate_limited {
        "rate_limited"
    } else {
        outcome_of(exit_code)
    }
}

/// Record a gated call's outcome in the circuit breaker, the
/// reference's `record_success` / `record_failure`: a `created`
/// call resets the consecutive-failure count; a `rate_limited`
/// call increments it and, at `BREAKER_FAILURES` with the circuit
/// shut, opens the circuit for `BREAKER_OPEN_SECONDS` and appends
/// the reference's alert record. Any other outcome records
/// nothing. Returns `(failures, open_until)` when this recording
/// opened the circuit. The breaker is live in both modes.
pub fn record_outcome(
    settings: &Settings,
    outcome: &str,
    now: f64,
) -> Result<Option<(i64, f64)>, Refusal> {
    match outcome {
        "created" => {
            record_success(settings)?;
            Ok(None)
        }
        "rate_limited" => record_failure(settings, now),
        _ => Ok(None),
    }
}

fn record_success(settings: &Settings) -> Result<(), Refusal> {
    let conn = open_state(&settings.state_path)?;
    init_meta(&conn, SystemClock.now())?;
    txn(&conn, || {
        let failures = meta_get(&conn, "consecutive_failures")?
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(0);
        if failures != 0 {
            meta_set(&conn, "consecutive_failures", "0")?;
        }
        Ok(())
    })
}

fn record_failure(settings: &Settings, now: f64) -> Result<Option<(i64, f64)>, Refusal> {
    let conn = open_state(&settings.state_path)?;
    init_meta(&conn, now)?;
    let (failures, opened) = txn(&conn, || {
        // Read meta directly, as the reference does: circuit_state
        // may itself transact (the expiry reset), and a nested
        // BEGIN IMMEDIATE would fail.
        let mut open_until = meta_f64(&conn, "circuit_open_until")?;
        let mut failures = meta_get(&conn, "consecutive_failures")?
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(0);
        if open_until > 0.0 && now >= open_until {
            open_until = 0.0;
            failures = 0;
            meta_set(&conn, "circuit_open_until", "0")?;
        }
        failures += 1;
        meta_set(&conn, "consecutive_failures", &failures.to_string())?;
        meta_set(&conn, "last_failure_epoch", &store_f64(now))?;
        let mut opened = None;
        if failures >= BREAKER_FAILURES && open_until == 0.0 {
            open_until = now + BREAKER_OPEN_SECONDS;
            meta_set(&conn, "circuit_open_until", &store_f64(open_until))?;
            opened = Some(open_until);
        }
        Ok((failures, opened))
    })?;
    if let Some(open_until) = opened {
        append_alert(settings, now, failures, open_until)?;
    }
    Ok(opened.map(|open_until| (failures, open_until)))
}

fn append_alert(
    settings: &Settings,
    now: f64,
    failures: i64,
    open_until: f64,
) -> Result<(), Refusal> {
    use std::io::Write;
    let record = serde_json::json!({
        "ts": iso(now),
        "event": "circuit_open",
        "failures": failures,
        "open_until": iso(open_until),
        "note": "content creation stopped for 15 minutes (hatch#13 circuit breaker)",
    });
    let path = settings.alerts_log_path();
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut f| writeln!(f, "{record}"))
        .map_err(|e| infra(format!("cannot write {}: {e}", path.display())))
}

/// The stderr brief for a circuit this recording just opened, in
/// the reference's words.
pub fn circuit_open_notice(failures: i64, open_until: f64) -> String {
    format!(
        "content-throttle: CIRCUIT OPEN after {failures} consecutive rate-limit \
         failures; no content creation until {}",
        iso(open_until)
    )
}

/// Run one call through the whole gate, in the reference's order:
/// throttle slot, ledger reservation, the GitHub request (`post`),
/// ledger finalisation, slot release. A refusal returns before
/// `post` runs. `fleet gh --raw` uses this; the rotation path
/// performs the same steps around its own request.
pub fn run_gated(
    settings: &Settings,
    clock: &mut dyn Clock,
    args: &[String],
    post: impl FnOnce() -> (i32, Option<Vec<u8>>),
) -> Result<i32, Refusal> {
    let slot = gate_with(settings, clock, args)?;
    let pending = if slot.is_some() {
        gh_content_ledger::start_at(args, &settings.ledger_path)
            .map_err(|e| infra(format!("content-ledger reserve failed ({e})")))?
    } else {
        None
    };
    let (code, stdout) = post();
    if let Some(pending) = &pending {
        match gh_content_ledger::finish(pending, code, stdout.as_deref()) {
            Ok(Some(notice)) => eprintln!("fleet gh: {notice}"),
            Ok(None) => {}
            Err(e) => eprintln!(
                "fleet gh: content-ledger finalize failed ({e}); \
                 the create stands, the ledger is short one outcome"
            ),
        }
    }
    if let Some(slot) = slot {
        let id = slot.id();
        let outcome = outcome_of(code);
        if let Err(e) = slot.release(outcome, clock.now()) {
            eprintln!(
                "fleet gh: WARNING: throttle slot {id} release failed ({e}); \
                 it expires on its own"
            );
        }
        note_outcome(settings, outcome, clock.now());
    }
    Ok(code)
}

/// Record a finished call's outcome in the breaker, loudly when
/// the recording opens the circuit, as a warning when the
/// recording itself fails (the call's own result stands either
/// way — the posture of the ledger finalize above).
pub fn note_outcome(settings: &Settings, outcome: &str, now: f64) {
    match record_outcome(settings, outcome, now) {
        Ok(Some((failures, open_until))) => {
            eprintln!("fleet gh: {}", circuit_open_notice(failures, open_until));
        }
        Ok(None) => {}
        Err(e) => eprintln!(
            "fleet gh: WARNING: circuit-breaker recording failed ({e}); \
             the failure count is short one outcome"
        ),
    }
}

#[cfg(test)]
#[path = "gh_content_throttle_tests.rs"]
mod tests;
