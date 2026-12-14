//! OpenCode sweep leg (#18763, slice E5 of the continuous-ingestion
//! design for #9097).
//!
//! Runs the OpenCode adapter ([`crate::opencode`]) on a cursor, so
//! OpenCode sessions reach staging through the sweep runner
//! ([`crate::sweep`]) instead of a full manual re-read. The decisions
//! come from the sources inventory (`doc/atlas-sources-inventory.md`
//! §4a):
//!
//! - The cursor is `session_message.time_created` (indexed). Each run
//!   reads the sessions that gained a message at or after the cursor,
//!   plus the sessions an earlier run left held.
//! - A session is final once `session_v2.time_idle` is set and no
//!   message is newer than it. Until then it is a held candidate
//!   (`Hold(None)`), and its messages are not read.
//! - `session_v2.time_updated` is never consulted: bulk archive passes
//!   move it on sessions with no new conversation.
//! - The delta key is the session id plus its highest `seq`, folded into
//!   the candidate's content address together with the staged text, so
//!   a session that wakes and finalizes again restages, and an
//!   unchanged one rejects as `duplicate-content`.
//! - Only `type=text` parts are read (the adapter's rule). Reasoning
//!   text waits on the inventory's §4c decision.
//!
//! Only v2 sessions are swept. Legacy-only sessions (the handful the
//! v2 migration left behind) stay with the manual adapter run.
//!
//! The cursor lives beside the runner state as
//! [`CURSOR_FILE`] and advances only after the run completed, which is
//! after the runner has written its manifest (design §2). A crash in
//! between re-reads the same window, and content addressing turns the
//! repeat into `duplicate-content` rejects.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::classify::{detect_secret_patterns, sha256_hex};
use crate::error::{Error, Result};
use crate::opencode::{ms_iso, v2_messages};
use crate::session_stage::{SessionRecord, stage_session};
use crate::shards::Tier;
use crate::sweep::{
    CandidateFacts, EnvelopeLine, FilterOutcome, Measurements, RunOutcome, RunRequest, RunStatus,
    SourceClass, filter_candidate, load_state, run_once_with_landing,
};

/// The cursor file, kept in the runner's state directory.
pub const CURSOR_FILE: &str = "opencode-cursor.json";

/// Prefix of every candidate's `source_ref`.
pub const SOURCE_REF_PREFIX: &str = "opencode-session:";

/// Where the OpenCode leg resumes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct OpencodeCursor {
    /// Highest `session_message.time_created` (epoch ms) read so far.
    /// The next read starts here, inclusively, so a message written in
    /// the same millisecond after the read is not lost.
    pub after_ms: Option<i64>,
    /// Sessions a run held (not yet final, or secret-tier): re-checked
    /// on every run until they are decided.
    pub pending: BTreeSet<String>,
}

/// Load the cursor (an absent file is a fresh cursor).
pub fn load_cursor(state_dir: &Path) -> Result<OpencodeCursor> {
    let path = state_dir.join(CURSOR_FILE);
    if !path.exists() {
        return Ok(OpencodeCursor::default());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::backend(format!("opencode sweep: read {}: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| Error::backend(format!("opencode sweep: parse {}: {e}", path.display())))
}

/// Persist the cursor through a temp file and a rename.
pub fn save_cursor(state_dir: &Path, cursor: &OpencodeCursor) -> Result<()> {
    std::fs::create_dir_all(state_dir).map_err(|e| {
        Error::backend(format!(
            "opencode sweep: create {}: {e}",
            state_dir.display()
        ))
    })?;
    let path = state_dir.join(CURSOR_FILE);
    let tmp = state_dir.join(format!("{CURSOR_FILE}.tmp"));
    let text = serde_json::to_string_pretty(cursor)
        .map_err(|e| Error::backend(format!("opencode sweep: serialize cursor: {e}")))?;
    std::fs::write(&tmp, text)
        .map_err(|e| Error::backend(format!("opencode sweep: write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| Error::backend(format!("opencode sweep: rename to {}: {e}", path.display())))
}

/// One discovered session. `session` is present only for final
/// sessions, which are the only ones whose messages are read.
#[derive(Clone, Debug)]
pub struct OpencodeCandidate {
    pub session_id: String,
    pub facts: CandidateFacts,
    pub session: Option<SessionRecord>,
}

/// What one discovery pass found.
#[derive(Clone, Debug, Default)]
pub struct OpencodeDiscovery {
    pub candidates: Vec<OpencodeCandidate>,
    /// Highest `time_created` in the cursor window, if it held rows.
    pub read_max_ms: Option<i64>,
    /// Sessions with messages but no `session_v2` row (deleted or never
    /// written). Reported, never staged.
    pub gone: Vec<String>,
}

/// The default sensitivity rule: a session whose staged text matches a
/// structure-backed secret pattern is secret-tier, and is held.
#[must_use]
pub fn classify_by_secret_patterns(session: &SessionRecord) -> Tier {
    if session
        .messages
        .iter()
        .any(|message| !detect_secret_patterns(&message.text).is_empty())
    {
        Tier::Secret
    } else {
        Tier::Internal
    }
}

fn sweep_error(db_path: &Path, what: &str, error: rusqlite::Error) -> Error {
    Error::backend(format!(
        "opencode sweep: {what} in {}: {error}",
        db_path.display()
    ))
}

fn require_v2_schema(conn: &Connection, db_path: &Path) -> Result<()> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info('session_v2')")
        .map_err(|e| sweep_error(db_path, "reading the session_v2 columns", e))?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| sweep_error(db_path, "reading the session_v2 columns", e))?
        .collect::<std::result::Result<HashSet<_>, _>>()
        .map_err(|e| sweep_error(db_path, "reading the session_v2 columns", e))?;
    for needed in ["id", "title", "time_created", "time_idle"] {
        if !columns.contains(needed) {
            return Err(Error::fatal(format!(
                "opencode sweep: {} has no session_v2.{needed} column; the sweep needs the \
                 v2 store with its idle marker (run the manual adapter for older stores)",
                db_path.display()
            )));
        }
    }
    Ok(())
}

/// Discover the sessions this run must decide: every session with a
/// message at or after `cursor.after_ms`, plus `cursor.pending`. Opens
/// the store read-only and writes nothing.
pub fn discover_opencode_sessions(
    db_path: &Path,
    cursor: &OpencodeCursor,
    mut classify: impl FnMut(&SessionRecord) -> Tier,
) -> Result<OpencodeDiscovery> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| sweep_error(db_path, "opening the store", e))?;
    require_v2_schema(&conn, db_path)?;

    let mut session_ids: BTreeSet<String> = BTreeSet::new();
    let mut read_max_ms: Option<i64> = None;
    {
        // Two statements rather than `?1 IS NULL OR …`, so the bounded
        // read can use the `time_created` index.
        let sql = if cursor.after_ms.is_some() {
            "SELECT session_id, MAX(time_created) FROM session_message \
             WHERE time_created >= ?1 GROUP BY session_id"
        } else {
            "SELECT session_id, MAX(time_created) FROM session_message \
             WHERE ?1 IS NULL GROUP BY session_id"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| sweep_error(db_path, "reading the cursor window", e))?;
        let rows = stmt
            .query_map(params![cursor.after_ms], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
            })
            .map_err(|e| sweep_error(db_path, "reading the cursor window", e))?;
        for row in rows {
            let (sid, max_ms) =
                row.map_err(|e| sweep_error(db_path, "reading the cursor window", e))?;
            if let Some(ms) = max_ms {
                read_max_ms = Some(read_max_ms.map_or(ms, |m| m.max(ms)));
            }
            session_ids.insert(sid);
        }
    }
    session_ids.extend(cursor.pending.iter().cloned());

    let source_path = db_path.to_string_lossy().into_owned();
    let mut discovery = OpencodeDiscovery {
        read_max_ms,
        ..OpencodeDiscovery::default()
    };
    for sid in session_ids {
        let row: Option<(Option<String>, Option<i64>, Option<i64>)> = conn
            .query_row(
                "SELECT title, time_created, time_idle FROM session_v2 WHERE id = ?1",
                params![sid],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| sweep_error(db_path, "reading a session", e))?;
        let Some((title, created_ms, time_idle)) = row else {
            discovery.gone.push(sid);
            continue;
        };
        let (last_ms, max_seq): (Option<i64>, Option<i64>) = conn
            .query_row(
                "SELECT MAX(time_created), MAX(seq) FROM session_message WHERE session_id = ?1",
                params![sid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| sweep_error(db_path, "reading a session's last message", e))?;
        let terminal = match (time_idle, last_ms) {
            (Some(idle), Some(last)) => idle >= last,
            (Some(_), None) => true,
            (None, _) => false,
        };
        let source_ref = format!("{SOURCE_REF_PREFIX}{sid}");
        if !terminal {
            discovery.candidates.push(OpencodeCandidate {
                session_id: sid,
                facts: CandidateFacts {
                    source_ref,
                    ..CandidateFacts::default()
                },
                session: None,
            });
            continue;
        }
        let mut messages =
            v2_messages(&conn, &sid).map_err(|e| sweep_error(db_path, "reading messages", e))?;
        messages.retain(|message| matches!(message.role.as_str(), "user" | "assistant"));
        let record = SessionRecord {
            client: "opencode".into(),
            session_id: sid.clone(),
            title,
            created_at: created_ms.map(ms_iso),
            source_path: source_path.clone(),
            messages,
        };
        let bytes: u64 = record
            .messages
            .iter()
            .map(|message| message.text.len() as u64)
            .sum();
        let secret_tier = classify(&record) == Tier::Secret;
        let content_address = content_address(&sid, max_seq, &record);
        discovery.candidates.push(OpencodeCandidate {
            session_id: sid,
            facts: CandidateFacts {
                source_ref,
                bytes,
                content_address: Some(content_address),
                secret_tier,
                terminal: true,
                has_substance: !record.messages.is_empty(),
                ..CandidateFacts::default()
            },
            session: Some(record),
        });
    }
    Ok(discovery)
}

/// Content address of a final session: its id, its highest `seq`, and
/// every staged message (role, timestamp, text), length-prefixed so no
/// two different sessions can serialize alike.
fn content_address(sid: &str, max_seq: Option<i64>, record: &SessionRecord) -> String {
    let mut buf = Vec::new();
    let mut push = |field: &str| {
        buf.extend_from_slice(&(field.len() as u64).to_le_bytes());
        buf.extend_from_slice(field.as_bytes());
    };
    push("opencode-session/v1");
    push(sid);
    push(&max_seq.map_or_else(String::new, |seq| seq.to_string()));
    for message in &record.messages {
        push(&message.role);
        push(message.timestamp.as_deref().unwrap_or_default());
        push(&message.text);
    }
    format!("sha256:{}", sha256_hex(&buf))
}

/// The fixed parts of one run, chosen by the caller.
#[derive(Clone, Debug)]
pub struct OpencodeRunSpec {
    pub run_id: String,
    pub batch_id: String,
    pub host: String,
    /// ISO-8601 run timestamp.
    pub at: String,
    pub now_unix: u64,
    pub measurements: Measurements,
    pub envelope: Vec<EnvelopeLine>,
}

/// Build the runner's request for a discovery pass: one session-logs
/// run over the discovered candidates.
#[must_use]
pub fn build_run_request(spec: &OpencodeRunSpec, discovery: &OpencodeDiscovery) -> RunRequest {
    RunRequest {
        run_id: spec.run_id.clone(),
        batch_id: spec.batch_id.clone(),
        source_class: SourceClass::SessionLogs,
        host: spec.host.clone(),
        at: spec.at.clone(),
        now_unix: spec.now_unix,
        candidates: discovery
            .candidates
            .iter()
            .map(|candidate| candidate.facts.clone())
            .collect(),
        item_failures: Vec::new(),
        measurements: spec.measurements.clone(),
        envelope: spec.envelope.clone(),
        embed_usd: 0.0,
        embedding_ledger_ref: None,
        embedding_ledger: None,
        embed_usd_median: None,
    }
}

/// The cursor after a completed run: it moves to the highest message
/// time read, and keeps exactly the sessions the run held.
#[must_use]
pub fn next_cursor(
    previous: &OpencodeCursor,
    discovery: &OpencodeDiscovery,
    outcome: &RunOutcome,
) -> OpencodeCursor {
    let after_ms = match (previous.after_ms, discovery.read_max_ms) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let pending = outcome
        .records
        .iter()
        .filter(|record| record.outcome == "held")
        .filter_map(|record| record.source_ref.strip_prefix(SOURCE_REF_PREFIX))
        .map(str::to_string)
        .collect();
    OpencodeCursor { after_ms, pending }
}

/// The result of one leg run.
#[derive(Clone, Debug)]
pub struct OpencodeSweepResult {
    pub outcome: RunOutcome,
    pub cursor_before: OpencodeCursor,
    /// The saved cursor: unchanged unless the run completed.
    pub cursor_after: OpencodeCursor,
    pub gone: Vec<String>,
}

/// Run the leg once: discover from the stored cursor, run the sweep
/// (which stages each accepted session through
/// [`stage_session`](crate::session_stage::stage_session), the same
/// message-level staging the manual adapter uses), then advance the
/// cursor if and only if the run completed.
pub fn run_opencode_sweep(
    state_dir: &Path,
    db_path: &Path,
    stage_conn: &mut Connection,
    unit_id: &str,
    spec: &OpencodeRunSpec,
    classify: impl FnMut(&SessionRecord) -> Tier,
) -> Result<OpencodeSweepResult> {
    let cursor_before = load_cursor(state_dir)?;
    let discovery = discover_opencode_sessions(db_path, &cursor_before, classify)?;
    let request = build_run_request(spec, &discovery);
    let outcome = run_once_with_landing(state_dir, &request, |facts| {
        let session = discovery
            .candidates
            .iter()
            .find(|candidate| candidate.facts.source_ref == facts.source_ref)
            .and_then(|candidate| candidate.session.as_ref())
            .ok_or_else(|| {
                Error::fatal(format!(
                    "opencode sweep: accepted {} has no session read",
                    facts.source_ref
                ))
            })?;
        stage_session(stage_conn, unit_id, session, &spec.at)?;
        Ok(())
    })?;
    let cursor_after = if outcome.status == RunStatus::Completed {
        let next = next_cursor(&cursor_before, &discovery, &outcome);
        save_cursor(state_dir, &next)?;
        next
    } else {
        cursor_before.clone()
    };
    Ok(OpencodeSweepResult {
        outcome,
        cursor_before,
        cursor_after,
        gone: discovery.gone,
    })
}

/// One line of a dry run: what the filter would decide for a session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DryRunLine {
    pub source_ref: String,
    /// "accept" | "reject" | "hold" | "skip"
    pub decision: String,
    pub reason_code: Option<String>,
    pub bytes: u64,
}

/// Print-only pass: discover from the stored cursor and apply the
/// runner's filter against its landed set. Takes no lock, stages
/// nothing and writes no state or cursor.
pub fn dry_run_opencode_sweep(
    state_dir: &Path,
    db_path: &Path,
    classify: impl FnMut(&SessionRecord) -> Tier,
) -> Result<Vec<DryRunLine>> {
    let cursor = load_cursor(state_dir)?;
    let discovery = discover_opencode_sessions(db_path, &cursor, classify)?;
    let state = load_state(state_dir)?;
    let landed: HashSet<String> = state.landed.iter().cloned().collect();
    Ok(discovery
        .candidates
        .iter()
        .map(|candidate| {
            let (decision, reason) =
                match filter_candidate(SourceClass::SessionLogs, &candidate.facts, &landed) {
                    FilterOutcome::Accept => ("accept", None),
                    FilterOutcome::Reject(code) => ("reject", Some(code.name().to_string())),
                    FilterOutcome::Hold(code) => ("hold", code.map(|c| c.name().to_string())),
                    FilterOutcome::Skip => ("skip", None),
                };
            DryRunLine {
                source_ref: candidate.facts.source_ref.clone(),
                decision: decision.to_string(),
                reason_code: reason,
                bytes: candidate.facts.bytes,
            }
        })
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::stage::{list_staged_items, provision_staging_db};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-opencode-sweep-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    const GIB: u64 = 1024 * 1024 * 1024;

    fn spec(run: &str) -> OpencodeRunSpec {
        OpencodeRunSpec {
            run_id: run.into(),
            batch_id: format!("batch-{run}"),
            host: "laptop".into(),
            at: "2026-12-03T04:00:00Z".into(),
            now_unix: 1_796_000_000,
            measurements: Measurements {
                src_free_bytes: 500 * GIB,
                src_volume_bytes: 1000 * GIB,
                stg_free_bytes: 500 * GIB,
                ..Measurements::default()
            },
            envelope: Vec::new(),
        }
    }

    /// A v2 store with the idle marker. `s-done` is idle after its last
    /// message; `s-busy` has no idle marker; `s-woke` went idle and then
    /// got a newer message.
    fn store(dir: &Path) -> PathBuf {
        let path = dir.join("opencode.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (id TEXT, title TEXT, time_created INTEGER, \
                 time_updated INTEGER, time_idle INTEGER, idle_outcome TEXT);
             CREATE TABLE session_message (session_id TEXT, type TEXT, time_created INTEGER, \
                 data TEXT, seq INTEGER);
             INSERT INTO session_v2 VALUES ('s-done', 'Done', 1000, 9999, 1300, 'succeeded');
             INSERT INTO session_message VALUES ('s-done', 'user', 1100, '{\"text\":\"why?\"}', 1);
             INSERT INTO session_message VALUES ('s-done', 'assistant', 1200, \
                 '{\"content\":[{\"type\":\"reasoning\",\"text\":\"hidden\"},{\"type\":\"text\",\"text\":\"because\"}]}', 2);
             INSERT INTO session_v2 VALUES ('s-busy', 'Busy', 1000, 1000, NULL, NULL);
             INSERT INTO session_message VALUES ('s-busy', 'user', 1150, '{\"text\":\"still going\"}', 1);
             INSERT INTO session_v2 VALUES ('s-woke', 'Woke', 1000, 1000, 1100, 'succeeded');
             INSERT INTO session_message VALUES ('s-woke', 'user', 1050, '{\"text\":\"first\"}', 1);
             INSERT INTO session_message VALUES ('s-woke', 'user', 1250, '{\"text\":\"again\"}', 2);",
        )
        .unwrap();
        path
    }

    fn stage_db(dir: &Path) -> Connection {
        let path = dir.join("stage.db");
        provision_staging_db(&path).unwrap();
        Connection::open(&path).unwrap()
    }

    fn decision<'a>(lines: &'a [DryRunLine], sid: &str) -> &'a DryRunLine {
        lines
            .iter()
            .find(|line| line.source_ref == format!("{SOURCE_REF_PREFIX}{sid}"))
            .expect("session in dry run")
    }

    /// Oracle: only a session idle after its last message is final; the
    /// busy and the re-woken session are held, and reasoning text never
    /// reaches the staged record.
    #[test]
    fn finalization_follows_time_idle_and_reads_text_parts_only() {
        let dir = temp_dir("final");
        let db = store(&dir);
        let discovery =
            discover_opencode_sessions(&db, &OpencodeCursor::default(), |_| Tier::Internal)
                .unwrap();
        assert_eq!(discovery.read_max_ms, Some(1250));
        let by_id: BTreeMap<_, _> = discovery
            .candidates
            .iter()
            .map(|c| (c.session_id.as_str(), c))
            .collect();
        assert!(by_id["s-done"].facts.terminal);
        assert!(!by_id["s-busy"].facts.terminal);
        assert!(!by_id["s-woke"].facts.terminal);
        assert!(by_id["s-busy"].session.is_none());
        let done = by_id["s-done"].session.as_ref().unwrap();
        let texts: Vec<_> = done.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["why?", "because"]);
        assert_eq!(
            by_id["s-done"].facts.bytes,
            ("why?".len() + "because".len()) as u64
        );
    }

    /// Oracle: a run stages the final session, holds the others, and
    /// advances the cursor; a replay stages nothing new; a held session
    /// that finalizes later is picked up from `pending` even though its
    /// messages are older than the cursor.
    #[test]
    fn run_stages_final_sessions_then_picks_up_held_ones() {
        let dir = temp_dir("run");
        let db = store(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);

        let first = run_opencode_sweep(&state, &db, &mut conn, "unit-1", &spec("r1"), |_| {
            Tier::Internal
        })
        .unwrap();
        assert_eq!(first.outcome.status, RunStatus::Completed);
        let outcomes: BTreeMap<_, _> = first
            .outcome
            .records
            .iter()
            .map(|r| (r.source_ref.as_str(), r.outcome.as_str()))
            .collect();
        assert_eq!(outcomes["opencode-session:s-done"], "accepted");
        assert_eq!(outcomes["opencode-session:s-busy"], "held");
        assert_eq!(outcomes["opencode-session:s-woke"], "held");
        assert_eq!(first.cursor_after.after_ms, Some(1250));
        assert_eq!(
            first.cursor_after.pending,
            BTreeSet::from(["s-busy".to_string(), "s-woke".to_string()])
        );
        assert_eq!(load_cursor(&state).unwrap(), first.cursor_after);
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 2);

        // Replay: s-done is outside the window and not pending, so it is
        // not offered again; nothing new stages.
        let replay = run_opencode_sweep(&state, &db, &mut conn, "unit-1", &spec("r2"), |_| {
            Tier::Internal
        })
        .unwrap();
        assert!(replay.outcome.records.iter().all(|r| r.outcome == "held"));
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 2);

        // s-busy finalizes without a new message (older than the cursor).
        Connection::open(&db)
            .unwrap()
            .execute(
                "UPDATE session_v2 SET time_idle = 1400 WHERE id = 's-busy'",
                [],
            )
            .unwrap();
        let later = run_opencode_sweep(&state, &db, &mut conn, "unit-1", &spec("r3"), |_| {
            Tier::Internal
        })
        .unwrap();
        let busy = later
            .outcome
            .records
            .iter()
            .find(|r| r.source_ref == "opencode-session:s-busy")
            .unwrap();
        assert_eq!(busy.outcome, "accepted");
        assert_eq!(
            later.cursor_after.pending,
            BTreeSet::from(["s-woke".to_string()])
        );
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 3);
    }

    /// Oracle: a session that wakes after being staged comes back
    /// through the cursor window with a new content address, and its
    /// new message stages; the old one is not staged twice.
    #[test]
    fn a_session_that_wakes_restages_only_its_new_message() {
        let dir = temp_dir("wake");
        let db = store(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        run_opencode_sweep(&state, &db, &mut conn, "unit-1", &spec("r1"), |_| {
            Tier::Internal
        })
        .unwrap();
        let source = Connection::open(&db).unwrap();
        source
            .execute_batch(
                "INSERT INTO session_message VALUES ('s-done', 'user', 2000, '{\"text\":\"one more\"}', 3);
                 UPDATE session_v2 SET time_idle = 2100 WHERE id = 's-done';",
            )
            .unwrap();
        let next = run_opencode_sweep(&state, &db, &mut conn, "unit-1", &spec("r2"), |_| {
            Tier::Internal
        })
        .unwrap();
        let done = next
            .outcome
            .records
            .iter()
            .find(|r| r.source_ref == "opencode-session:s-done")
            .unwrap();
        assert_eq!(done.outcome, "accepted");
        let texts: Vec<_> = list_staged_items(&conn, Some("unit-1"))
            .unwrap()
            .into_iter()
            .map(|item| item.text)
            .collect();
        assert_eq!(texts.iter().filter(|t| t.as_str() == "why?").count(), 1);
        assert!(texts.iter().any(|t| t == "one more"));
        assert_eq!(next.cursor_after.after_ms, Some(2000));
    }

    /// Oracle: a secret-tier session is held with `secret-tier-held`,
    /// stays pending, and nothing of it is staged.
    #[test]
    fn secret_tier_sessions_are_held_and_stay_pending() {
        let dir = temp_dir("secret");
        let db = store(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let result = run_opencode_sweep(&state, &db, &mut conn, "unit-1", &spec("r1"), |s| {
            if s.session_id == "s-done" {
                Tier::Secret
            } else {
                Tier::Internal
            }
        })
        .unwrap();
        let done = result
            .outcome
            .records
            .iter()
            .find(|r| r.source_ref == "opencode-session:s-done")
            .unwrap();
        assert_eq!(done.outcome, "held");
        assert_eq!(done.reason_code.as_deref(), Some("secret-tier-held"));
        assert!(result.cursor_after.pending.contains("s-done"));
        assert!(list_staged_items(&conn, Some("unit-1")).unwrap().is_empty());
    }

    /// Oracle: the dry run reports the filter's decisions and writes no
    /// runner state, no cursor and no staging rows.
    #[test]
    fn dry_run_writes_nothing() {
        let dir = temp_dir("dry");
        let db = store(&dir);
        let state = dir.join("state");
        let lines = dry_run_opencode_sweep(&state, &db, |_| Tier::Internal).unwrap();
        assert_eq!(decision(&lines, "s-done").decision, "accept");
        assert_eq!(decision(&lines, "s-busy").decision, "hold");
        assert!(!state.exists());
    }

    /// Oracle: a run stopped by a guardrail leaves the cursor where it
    /// was, so the next run re-reads the same window.
    #[test]
    fn cursor_does_not_move_when_the_run_does_not_complete() {
        let dir = temp_dir("guard");
        let db = store(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let mut low = spec("r1");
        low.measurements.src_free_bytes = 0;
        let result =
            run_opencode_sweep(&state, &db, &mut conn, "unit-1", &low, |_| Tier::Internal).unwrap();
        assert_eq!(result.outcome.status, RunStatus::Aborted);
        assert_eq!(result.cursor_after, OpencodeCursor::default());
        assert!(!state.join(CURSOR_FILE).exists());
        assert!(list_staged_items(&conn, Some("unit-1")).unwrap().is_empty());
    }

    /// Oracle: a store without the idle marker is refused, not swept
    /// with every session held forever.
    #[test]
    fn a_store_without_time_idle_is_refused() {
        let dir = temp_dir("old");
        let path = dir.join("opencode.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE session_v2 (id TEXT, title TEXT, time_created INTEGER);
                 CREATE TABLE session_message (session_id TEXT, type TEXT, time_created INTEGER, data TEXT, seq INTEGER);",
            )
            .unwrap();
        let error =
            discover_opencode_sessions(&path, &OpencodeCursor::default(), |_| Tier::Internal)
                .unwrap_err();
        assert!(error.to_string().contains("time_idle"));
    }

    /// Oracle: messages whose session has no `session_v2` row are
    /// reported as gone and never become candidates.
    #[test]
    fn sessions_missing_from_session_v2_are_reported_gone() {
        let dir = temp_dir("gone");
        let db = store(&dir);
        Connection::open(&db)
            .unwrap()
            .execute(
                "INSERT INTO session_message VALUES ('s-ghost', 'user', 1500, '{\"text\":\"?\"}', 1)",
                [],
            )
            .unwrap();
        let discovery =
            discover_opencode_sessions(&db, &OpencodeCursor::default(), |_| Tier::Internal)
                .unwrap();
        assert_eq!(discovery.gone, ["s-ghost"]);
        assert!(
            discovery
                .candidates
                .iter()
                .all(|c| c.session_id != "s-ghost")
        );
    }
}
