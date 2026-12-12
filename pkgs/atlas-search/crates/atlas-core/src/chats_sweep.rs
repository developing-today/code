//! Chats sweep leg (#18762, slice E4 of the continuous-ingestion design
//! for #9097).
//!
//! Runs the conversation-export adapters ([`crate::muse`] and
//! [`crate::claude_export`]) as a sweep over the laptop export drop dirs,
//! so transcripts reach staging through the sweep runner
//! ([`crate::sweep`]) instead of a manual re-read. The decisions come
//! from the sources inventory (`doc/atlas-sources-inventory.md` §3a) and
//! the design's §3 Chats row:
//!
//! - The delta key is file identity (its path) plus a content hash. A
//!   file whose size and mtime match the cursor is not read again; a file
//!   whose bytes hash to the stored value is a touch, recorded without a
//!   restage. Only files whose content changed are parsed.
//! - Each conversation in a changed file is one session-logs candidate,
//!   content-addressed over its retained messages, so an unchanged
//!   conversation in a re-exported file rejects as `duplicate-content`
//!   and only edited or new conversations stage.
//! - The file's mtime (RFC 3339) is the staged items' `updated_at`, as
//!   §3a asks and as the memory connector already does for §3b.
//! - A file still settling (modified within the settle window) is open:
//!   it is held for finalization, unread, and re-checked next run.
//! - Internal tier. A conversation whose text matches a structure-backed
//!   secret pattern is held as `secret-tier-held` (#6059); its file stays
//!   out of the cursor, so it is re-offered every run until the route
//!   exists.
//!
//! Following the Muse import contract (#13607, `atlas-muse-import/v1`):
//! every drop is a delta. A file that disappears retires nothing (no
//! deletion by absence); it is reported as gone and dropped from the
//! cursor. Re-delivering identical bytes is a no-op.
//!
//! The cursor lives beside the runner state as [`CURSOR_FILE`] and
//! advances only after the run completed, which is after the runner has
//! written its manifest (design §2). A crash in between re-reads the
//! same files, and content addressing turns the repeat into
//! `duplicate-content` rejects. Nothing here enables a schedule (#7969).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::classify::{detect_secret_patterns, sha256_hex};
use crate::claude_export::parse_claude_export;
use crate::error::{Error, Result};
use crate::memory::system_time_rfc3339;
use crate::muse::{discover_muse_files, parse_muse_session};
use crate::session_stage::{SessionRecord, stage_session};
use crate::shards::Tier;
use crate::sweep::{
    CandidateFacts, EnvelopeLine, FilterOutcome, Measurements, RunOutcome, RunRequest, RunStatus,
    SourceClass, filter_candidate, load_state, run_once_with_landing,
};

/// The cursor file, kept in the runner's state directory.
pub const CURSOR_FILE: &str = "chats-cursor.json";

/// Prefix of a conversation candidate's `source_ref`
/// (`chat-export:<client>:<session id>`).
pub const SOURCE_REF_PREFIX: &str = "chat-export:";

/// Prefix of a whole-file candidate's `source_ref` (an open file, a file
/// with no conversation, or a file that failed to parse).
pub const FILE_REF_PREFIX: &str = "chat-export-file:";

/// Seconds a file must sit unmodified before it counts as final.
pub const DEFAULT_SETTLE_SECS: u64 = 120;

/// The deepest directory level searched for Claude `conversations.json`
/// files under a drop dir.
const CLAUDE_DROP_DEPTH: usize = 4;

/// Roles the staging core keeps, applied before staging as the manual
/// adapters do.
const KEEP_ROLES: [&str; 3] = ["user", "assistant", "human"];

/// Which adapter reads a drop dir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatsDropKind {
    /// `<root>/agent-*/sessions/*.jsonl`, one session per file.
    Muse,
    /// Every `conversations.json` under the root (or the root itself when
    /// it is a file), many conversations per file.
    ClaudeExport,
}

impl ChatsDropKind {
    /// Parse a CLI name (`muse` or `claude-export`).
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "muse" => Some(Self::Muse),
            "claude-export" | "claude" => Some(Self::ClaudeExport),
            _ => None,
        }
    }
}

/// One export drop dir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatsDrop {
    pub kind: ChatsDropKind,
    pub root: PathBuf,
}

/// What the cursor remembers about one file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct FileMark {
    pub size: u64,
    /// Modification time, epoch seconds.
    pub mtime_unix: i64,
    pub content_sha256: String,
    /// The file's mtime as RFC 3339, staged as `updated_at`.
    pub updated_at: Option<String>,
}

/// Where the chats leg resumes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ChatsCursor {
    /// Files not in `files` whose mtime is older than this are ignored:
    /// the start point a first run is seeded with, so the first run is
    /// not a backfill of every export ever dropped (#6019 §6). A file
    /// edited after it is read like any other.
    pub since_unix: Option<i64>,
    /// Files fully decided by an earlier completed run, by path.
    pub files: BTreeMap<String, FileMark>,
}

/// Load the cursor (an absent file is a fresh cursor).
pub fn load_cursor(state_dir: &Path) -> Result<ChatsCursor> {
    let path = state_dir.join(CURSOR_FILE);
    if !path.exists() {
        return Ok(ChatsCursor::default());
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| Error::backend(format!("chats sweep: read {}: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| Error::backend(format!("chats sweep: parse {}: {e}", path.display())))
}

/// Persist the cursor through a temp file and a rename.
pub fn save_cursor(state_dir: &Path, cursor: &ChatsCursor) -> Result<()> {
    fs::create_dir_all(state_dir)
        .map_err(|e| Error::backend(format!("chats sweep: create {}: {e}", state_dir.display())))?;
    let path = state_dir.join(CURSOR_FILE);
    let tmp = state_dir.join(format!("{CURSOR_FILE}.tmp"));
    let text = serde_json::to_string_pretty(cursor)
        .map_err(|e| Error::backend(format!("chats sweep: serialize cursor: {e}")))?;
    fs::write(&tmp, text)
        .map_err(|e| Error::backend(format!("chats sweep: write {}: {e}", tmp.display())))?;
    fs::rename(&tmp, &path)
        .map_err(|e| Error::backend(format!("chats sweep: rename to {}: {e}", path.display())))
}

/// One candidate. `session` is present only for a final conversation,
/// the only kind that stages.
#[derive(Clone, Debug)]
pub struct ChatsCandidate {
    /// The drop file it came from.
    pub file: String,
    pub facts: CandidateFacts,
    pub session: Option<SessionRecord>,
    /// The file's mtime as RFC 3339, staged as `updated_at`.
    pub updated_at: Option<String>,
}

/// A file whose content changed and was read this run. Its mark enters
/// the cursor after a completed run, unless one of its candidates was
/// held.
#[derive(Clone, Debug)]
pub struct ChangedFile {
    pub path: String,
    pub mark: FileMark,
}

/// What one discovery pass found.
#[derive(Clone, Debug, Default)]
pub struct ChatsDiscovery {
    pub candidates: Vec<ChatsCandidate>,
    pub changed: Vec<ChangedFile>,
    /// Files whose bytes matched the cursor despite a new size or mtime:
    /// their marks are refreshed, nothing restages.
    pub touched: Vec<ChangedFile>,
    /// Files the cursor knows that are no longer in any drop. Reported,
    /// never retired.
    pub gone: Vec<String>,
    /// Whole-file `source_ref`s that failed to parse (the runner counts
    /// them toward its dead-letter strikes).
    pub item_failures: Vec<String>,
    /// Files skipped because they are dead-lettered in the runner state.
    pub dead_lettered: Vec<String>,
    /// Files unchanged since the cursor (not read).
    pub unchanged: usize,
}

/// The default sensitivity rule: a conversation whose text matches a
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

/// List a drop's files in sorted order. A missing root is an empty drop.
pub fn list_drop_files(drop: &ChatsDrop) -> Result<Vec<PathBuf>> {
    let mut files = match drop.kind {
        ChatsDropKind::Muse => discover_muse_files(&drop.root)?,
        ChatsDropKind::ClaudeExport => {
            let mut found = Vec::new();
            if drop.root.is_file() {
                found.push(drop.root.clone());
            } else {
                walk_claude_drop(&drop.root, 0, &mut found)?;
            }
            found
        }
    };
    files.sort();
    files.dedup();
    Ok(files)
}

fn walk_claude_drop(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(Error::backend(format!(
                "chats sweep: listing {}: {error}",
                dir.display()
            )));
        }
    };
    for entry in entries {
        let entry = entry.map_err(|error| {
            Error::backend(format!(
                "chats sweep: reading entry in {}: {error}",
                dir.display()
            ))
        })?;
        // Symlinks are not followed, so a link loop cannot run away.
        let file_type = entry.file_type().map_err(|error| {
            Error::backend(format!(
                "chats sweep: reading {}: {error}",
                entry.path().display()
            ))
        })?;
        if file_type.is_dir() {
            if depth < CLAUDE_DROP_DEPTH {
                walk_claude_drop(&entry.path(), depth + 1, found)?;
            }
        } else if file_type.is_file() && entry.file_name() == "conversations.json" {
            found.push(entry.path());
        }
    }
    Ok(())
}

fn mtime_unix(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Discover what this run must decide. Reads the drops, writes nothing.
///
/// `now_unix` decides which files are still settling: a file modified
/// less than `settle_secs` ago is held, unread.
pub fn discover_chats(
    drops: &[ChatsDrop],
    cursor: &ChatsCursor,
    dead_letters: &HashSet<String>,
    now_unix: u64,
    settle_secs: u64,
    mut classify: impl FnMut(&SessionRecord) -> Tier,
) -> Result<ChatsDiscovery> {
    let mut discovery = ChatsDiscovery::default();
    let mut present: HashSet<String> = HashSet::new();
    let now = i64::try_from(now_unix).unwrap_or(i64::MAX);
    let settle = i64::try_from(settle_secs).unwrap_or(i64::MAX);

    for drop in drops {
        for path in list_drop_files(drop)? {
            let key = path.to_string_lossy().into_owned();
            if !present.insert(key.clone()) {
                continue;
            }
            let file_ref = format!("{FILE_REF_PREFIX}{key}");
            if dead_letters.contains(&file_ref) {
                discovery.dead_lettered.push(key);
                continue;
            }
            let meta = fs::metadata(&path).map_err(|e| {
                Error::backend(format!("chats sweep: stat {}: {e}", path.display()))
            })?;
            let size = meta.len();
            let mtime = mtime_unix(&meta);
            let known = cursor.files.get(&key);
            if let Some(mark) = known
                && mark.size == size
                && mark.mtime_unix == mtime
            {
                discovery.unchanged += 1;
                continue;
            }
            if known.is_none()
                && let Some(since) = cursor.since_unix
                && mtime < since
            {
                discovery.unchanged += 1;
                continue;
            }
            let updated_at = meta.modified().ok().and_then(system_time_rfc3339);
            if now.saturating_sub(mtime) < settle {
                // Still being written: hold the file, read nothing.
                discovery.candidates.push(ChatsCandidate {
                    file: key,
                    facts: CandidateFacts {
                        source_ref: file_ref,
                        bytes: size,
                        ..CandidateFacts::default()
                    },
                    session: None,
                    updated_at,
                });
                continue;
            }
            let bytes = fs::read(&path).map_err(|e| {
                Error::backend(format!("chats sweep: read {}: {e}", path.display()))
            })?;
            let mark = FileMark {
                size,
                mtime_unix: mtime,
                content_sha256: sha256_hex(&bytes),
                updated_at: updated_at.clone(),
            };
            if known.is_some_and(|old| old.content_sha256 == mark.content_sha256) {
                discovery.touched.push(ChangedFile { path: key, mark });
                continue;
            }
            let sessions = match drop.kind {
                ChatsDropKind::Muse => parse_muse_session(&path, &bytes).into_iter().collect(),
                ChatsDropKind::ClaudeExport => match parse_claude_export(&key, &bytes) {
                    Ok(sessions) => sessions,
                    Err(_) => {
                        // Not a JSON array (a torn copy, a wrong file):
                        // a per-item failure, retried until dead-lettered.
                        discovery.item_failures.push(file_ref);
                        continue;
                    }
                },
            };
            let mut any = false;
            for mut session in sessions {
                session
                    .messages
                    .retain(|message| KEEP_ROLES.contains(&message.role.as_str()));
                if session.messages.is_empty() {
                    continue;
                }
                any = true;
                let secret_tier = classify(&session) == Tier::Secret;
                let bytes: u64 = session
                    .messages
                    .iter()
                    .map(|message| message.text.len() as u64)
                    .sum();
                discovery.candidates.push(ChatsCandidate {
                    file: key.clone(),
                    facts: CandidateFacts {
                        source_ref: format!(
                            "{SOURCE_REF_PREFIX}{}:{}",
                            session.client, session.session_id
                        ),
                        bytes,
                        content_address: Some(content_address(&session)),
                        secret_tier,
                        terminal: true,
                        has_substance: true,
                        ..CandidateFacts::default()
                    },
                    session: Some(session),
                    updated_at: updated_at.clone(),
                });
            }
            if !any {
                // A final file with no retained conversation: recorded as
                // a `no-question` reject, so the evidence shows it was seen.
                discovery.candidates.push(ChatsCandidate {
                    file: key.clone(),
                    facts: CandidateFacts {
                        source_ref: file_ref,
                        bytes: size,
                        content_address: Some(format!("sha256:{}", mark.content_sha256)),
                        terminal: true,
                        has_substance: false,
                        ..CandidateFacts::default()
                    },
                    session: None,
                    updated_at,
                });
            }
            discovery.changed.push(ChangedFile { path: key, mark });
        }
    }
    discovery.gone = cursor
        .files
        .keys()
        .filter(|path| !present.contains(*path))
        .cloned()
        .collect();
    Ok(discovery)
}

/// Content address of a conversation: its client, id and every retained
/// message (role, timestamp, text), length-prefixed so no two different
/// conversations can serialize alike.
fn content_address(session: &SessionRecord) -> String {
    let mut buf = Vec::new();
    let mut push = |field: &str| {
        buf.extend_from_slice(&(field.len() as u64).to_le_bytes());
        buf.extend_from_slice(field.as_bytes());
    };
    push("chat-export-session/v1");
    push(&session.client);
    push(&session.session_id);
    for message in &session.messages {
        push(&message.role);
        push(message.timestamp.as_deref().unwrap_or_default());
        push(&message.text);
    }
    format!("sha256:{}", sha256_hex(&buf))
}

/// The fixed parts of one run, chosen by the caller.
#[derive(Clone, Debug)]
pub struct ChatsRunSpec {
    pub run_id: String,
    pub batch_id: String,
    pub host: String,
    /// ISO-8601 run timestamp.
    pub at: String,
    pub now_unix: u64,
    pub settle_secs: u64,
    pub measurements: Measurements,
    pub envelope: Vec<EnvelopeLine>,
}

/// Build the runner's request for a discovery pass: one session-logs
/// run over the discovered candidates. This is the request
/// `atlas-sweep run-once` takes.
#[must_use]
pub fn build_run_request(spec: &ChatsRunSpec, discovery: &ChatsDiscovery) -> RunRequest {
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
        item_failures: discovery.item_failures.clone(),
        measurements: spec.measurements.clone(),
        envelope: spec.envelope.clone(),
        embed_usd: 0.0,
        embedding_ledger_ref: None,
        embedding_ledger: None,
        embed_usd_median: None,
    }
}

/// The cursor after a completed run: every changed or touched file whose
/// candidates were all decided gets its mark; a file with a held
/// candidate stays out, so it is read again next run; gone files drop.
#[must_use]
pub fn next_cursor(
    previous: &ChatsCursor,
    discovery: &ChatsDiscovery,
    outcome: &RunOutcome,
) -> ChatsCursor {
    let held: HashSet<&str> = outcome
        .records
        .iter()
        .filter(|record| record.outcome == "held")
        .map(|record| record.source_ref.as_str())
        .collect();
    let held_files: HashSet<&str> = discovery
        .candidates
        .iter()
        .filter(|candidate| held.contains(candidate.facts.source_ref.as_str()))
        .map(|candidate| candidate.file.as_str())
        .collect();
    let mut next = previous.clone();
    for path in &discovery.gone {
        next.files.remove(path);
    }
    for file in discovery.changed.iter().chain(&discovery.touched) {
        if held_files.contains(file.path.as_str()) {
            next.files.remove(&file.path);
        } else {
            next.files.insert(file.path.clone(), file.mark.clone());
        }
    }
    next
}

/// The result of one leg run.
#[derive(Clone, Debug)]
pub struct ChatsSweepResult {
    pub outcome: RunOutcome,
    pub cursor_before: ChatsCursor,
    /// The saved cursor: unchanged unless the run completed.
    pub cursor_after: ChatsCursor,
    pub gone: Vec<String>,
    pub dead_lettered: Vec<String>,
}

/// Run the leg once: discover from the stored cursor, run the sweep
/// (which stages each accepted conversation through
/// [`stage_session`](crate::session_stage::stage_session), the same
/// message-level staging the manual adapters use, with the file's mtime
/// as `updated_at`), then advance the cursor if and only if the run
/// completed.
pub fn run_chats_sweep(
    state_dir: &Path,
    drops: &[ChatsDrop],
    stage_conn: &mut Connection,
    unit_id: &str,
    spec: &ChatsRunSpec,
    classify: impl FnMut(&SessionRecord) -> Tier,
) -> Result<ChatsSweepResult> {
    let cursor_before = load_cursor(state_dir)?;
    let state = load_state(state_dir)?;
    let dead_letters: HashSet<String> = state.dead_letters.iter().cloned().collect();
    let discovery = discover_chats(
        drops,
        &cursor_before,
        &dead_letters,
        spec.now_unix,
        spec.settle_secs,
        classify,
    )?;
    let request = build_run_request(spec, &discovery);
    let outcome = run_once_with_landing(state_dir, &request, |facts| {
        let candidate = discovery
            .candidates
            .iter()
            .find(|candidate| {
                candidate.facts.source_ref == facts.source_ref
                    && candidate.facts.content_address == facts.content_address
            })
            .filter(|candidate| candidate.session.is_some())
            .ok_or_else(|| {
                Error::fatal(format!(
                    "chats sweep: accepted {} has no conversation read",
                    facts.source_ref
                ))
            })?;
        if let Some(session) = &candidate.session {
            let updated_at = candidate.updated_at.as_deref().unwrap_or(&spec.at);
            stage_session(stage_conn, unit_id, session, updated_at)?;
        }
        Ok(())
    })?;
    let cursor_after = if outcome.status == RunStatus::Completed {
        let next = next_cursor(&cursor_before, &discovery, &outcome);
        save_cursor(state_dir, &next)?;
        next
    } else {
        cursor_before.clone()
    };
    Ok(ChatsSweepResult {
        outcome,
        cursor_before,
        cursor_after,
        gone: discovery.gone,
        dead_lettered: discovery.dead_lettered,
    })
}

/// One line of a dry run: what the filter would decide for a candidate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DryRunLine {
    pub source_ref: String,
    pub file: String,
    /// "accept" | "reject" | "hold" | "skip"
    pub decision: String,
    pub reason_code: Option<String>,
    pub bytes: u64,
    pub updated_at: Option<String>,
}

/// Print-only pass: discover from `cursor` and apply the runner's filter
/// against its landed set. Takes no lock, stages nothing and writes no
/// state or cursor.
pub fn dry_run_chats_sweep(
    state_dir: &Path,
    drops: &[ChatsDrop],
    cursor: &ChatsCursor,
    now_unix: u64,
    settle_secs: u64,
    classify: impl FnMut(&SessionRecord) -> Tier,
) -> Result<(Vec<DryRunLine>, ChatsDiscovery)> {
    let state = load_state(state_dir)?;
    let dead_letters: HashSet<String> = state.dead_letters.iter().cloned().collect();
    let discovery = discover_chats(
        drops,
        cursor,
        &dead_letters,
        now_unix,
        settle_secs,
        classify,
    )?;
    let mut landed: HashSet<String> = state.landed.iter().cloned().collect();
    let lines = discovery
        .candidates
        .iter()
        .map(|candidate| {
            let outcome = filter_candidate(SourceClass::SessionLogs, &candidate.facts, &landed);
            let (decision, reason) = match outcome {
                FilterOutcome::Accept => ("accept", None),
                FilterOutcome::Reject(code) => ("reject", Some(code.name().to_string())),
                FilterOutcome::Hold(code) => ("hold", code.map(|c| c.name().to_string())),
                FilterOutcome::Skip => ("skip", None),
            };
            // A conversation that appears twice in one run lands once.
            if outcome == FilterOutcome::Accept
                && let Some(address) = &candidate.facts.content_address
            {
                landed.insert(address.clone());
            }
            DryRunLine {
                source_ref: candidate.facts.source_ref.clone(),
                file: candidate.file.clone(),
                decision: decision.to_string(),
                reason_code: reason,
                bytes: candidate.facts.bytes,
                updated_at: candidate.updated_at.clone(),
            }
        })
        .collect();
    Ok((lines, discovery))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::stage::{list_staged_items, provision_staging_db};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-chats-sweep-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    const GIB: u64 = 1024 * 1024 * 1024;

    /// Far enough after every fixture write that all files have settled.
    fn later() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 10 * DEFAULT_SETTLE_SECS
    }

    fn spec(run: &str, now_unix: u64) -> ChatsRunSpec {
        ChatsRunSpec {
            run_id: run.into(),
            batch_id: format!("batch-{run}"),
            host: "laptop".into(),
            at: "2026-12-03T04:00:00Z".into(),
            now_unix,
            settle_secs: DEFAULT_SETTLE_SECS,
            measurements: Measurements {
                src_free_bytes: 500 * GIB,
                src_volume_bytes: 1000 * GIB,
                stg_free_bytes: 500 * GIB,
                ..Measurements::default()
            },
            envelope: Vec::new(),
        }
    }

    fn muse_line(role: &str, text: &str) -> String {
        serde_json::json!({
            "created_at": "2026-12-01T00:00:00Z",
            "item": {"type": "message", "role": role, "text": text},
        })
        .to_string()
    }

    fn write_muse(root: &Path, agent: &str, session: &str, lines: &[String]) -> PathBuf {
        let dir = root.join(format!("agent-{agent}")).join("sessions");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{session}.jsonl"));
        let mut body = lines.join("\n");
        body.push('\n');
        fs::write(&path, body).unwrap();
        path
    }

    fn conversation(uuid: &str, texts: &[(&str, &str)]) -> serde_json::Value {
        serde_json::json!({
            "uuid": uuid,
            "name": format!("Conversation {uuid}"),
            "created_at": "2026-12-01T00:00:00Z",
            "chat_messages": texts.iter().map(|(sender, text)| serde_json::json!({
                "sender": sender, "text": text, "created_at": "2026-12-01T00:00:01Z",
            })).collect::<Vec<_>>(),
        })
    }

    fn write_claude(root: &Path, export: &str, convs: &[serde_json::Value]) -> PathBuf {
        let dir = root.join(export);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("conversations.json");
        fs::write(&path, serde_json::to_string(convs).unwrap()).unwrap();
        path
    }

    /// Two drops: Muse with `s1`, and one Claude export with `c1`, `c2`.
    fn fixture(dir: &Path) -> Vec<ChatsDrop> {
        let muse = dir.join("muse");
        let claude = dir.join("claude");
        write_muse(
            &muse,
            "a",
            "s1",
            &[muse_line("user", "why?"), muse_line("assistant", "because")],
        );
        write_claude(
            &claude,
            "export-1",
            &[
                conversation("c1", &[("human", "hello"), ("assistant", "hi")]),
                conversation("c2", &[("human", "plan?"), ("assistant", "this")]),
            ],
        );
        vec![
            ChatsDrop {
                kind: ChatsDropKind::Muse,
                root: muse,
            },
            ChatsDrop {
                kind: ChatsDropKind::ClaudeExport,
                root: claude,
            },
        ]
    }

    fn stage_db(dir: &Path) -> Connection {
        let path = dir.join("stage.db");
        provision_staging_db(&path).unwrap();
        Connection::open(&path).unwrap()
    }

    fn outcome_of<'a>(result: &'a ChatsSweepResult, source_ref: &str) -> &'a str {
        result
            .outcome
            .records
            .iter()
            .find(|r| r.source_ref == source_ref)
            .map_or("missing", |r| r.outcome.as_str())
    }

    /// Oracle: the first run stages every conversation from both drops
    /// with the file's mtime as `updated_at`, and records each file in
    /// the cursor.
    #[test]
    fn first_run_stages_both_drops_and_records_the_files() {
        let dir = temp_dir("first");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let result = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", later()),
            |_| Tier::Internal,
        )
        .unwrap();
        assert_eq!(result.outcome.status, RunStatus::Completed);
        assert_eq!(outcome_of(&result, "chat-export:muse:s1"), "accepted");
        assert_eq!(outcome_of(&result, "chat-export:claude:c1"), "accepted");
        assert_eq!(outcome_of(&result, "chat-export:claude:c2"), "accepted");
        assert_eq!(result.cursor_after.files.len(), 2);
        assert_eq!(load_cursor(&state).unwrap(), result.cursor_after);
        let items = list_staged_items(&conn, Some("unit-1")).unwrap();
        assert_eq!(items.len(), 6);
        let mark = result.cursor_after.files.values().next().unwrap();
        let updated_at = mark.updated_at.clone().unwrap();
        assert!(updated_at.ends_with('Z'));
        assert!(items.iter().all(|item| item.created_at == updated_at));
    }

    /// Oracle: a replay over the same files reads nothing (size and mtime
    /// match the cursor) and stages nothing new.
    #[test]
    fn replay_reads_nothing_and_stages_nothing() {
        let dir = temp_dir("replay");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let now = later();
        run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", now),
            |_| Tier::Internal,
        )
        .unwrap();
        let replay = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r2", now),
            |_| Tier::Internal,
        )
        .unwrap();
        assert!(replay.outcome.records.is_empty());
        assert_eq!(replay.cursor_after, replay.cursor_before);
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 6);
    }

    /// Oracle: a re-export that keeps `c1` and edits `c2` restages only
    /// `c2`; the unchanged conversation rejects as `duplicate-content`.
    #[test]
    fn a_changed_export_restages_only_changed_conversations() {
        let dir = temp_dir("edit");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let now = later();
        run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", now),
            |_| Tier::Internal,
        )
        .unwrap();
        write_claude(
            &dir.join("claude"),
            "export-1",
            &[
                conversation("c1", &[("human", "hello"), ("assistant", "hi")]),
                conversation(
                    "c2",
                    &[("human", "plan?"), ("assistant", "this"), ("human", "more")],
                ),
            ],
        );
        let next = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r2", now),
            |_| Tier::Internal,
        )
        .unwrap();
        let c1 = next
            .outcome
            .records
            .iter()
            .find(|r| r.source_ref == "chat-export:claude:c1")
            .unwrap();
        assert_eq!(c1.outcome, "rejected");
        assert_eq!(c1.reason_code.as_deref(), Some("duplicate-content"));
        assert_eq!(outcome_of(&next, "chat-export:claude:c2"), "accepted");
        assert_eq!(outcome_of(&next, "chat-export:muse:s1"), "missing");
        let texts: Vec<_> = list_staged_items(&conn, Some("unit-1"))
            .unwrap()
            .into_iter()
            .map(|item| item.text)
            .collect();
        assert_eq!(texts.len(), 7);
        assert_eq!(texts.iter().filter(|t| t.as_str() == "plan?").count(), 1);
        assert!(texts.iter().any(|t| t == "more"));
    }

    /// Oracle: a file rewritten with identical bytes is a touch: its mark
    /// refreshes, nothing is offered to the runner, nothing restages.
    #[test]
    fn identical_bytes_are_a_no_op() {
        let dir = temp_dir("touch");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let now = later();
        let first = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", now),
            |_| Tier::Internal,
        )
        .unwrap();
        let mut cursor = first.cursor_after.clone();
        for mark in cursor.files.values_mut() {
            mark.mtime_unix -= 1;
        }
        save_cursor(&state, &cursor).unwrap();
        let again = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r2", now),
            |_| Tier::Internal,
        )
        .unwrap();
        assert!(again.outcome.records.is_empty());
        assert_eq!(again.cursor_after, first.cursor_after);
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 6);
    }

    /// Oracle: a file modified inside the settle window is held for
    /// finalization, unread, and stays out of the cursor; once it has
    /// settled it stages.
    #[test]
    fn files_still_settling_are_held_then_staged() {
        let dir = temp_dir("settle");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let just_now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let early = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", just_now),
            |_| Tier::Internal,
        )
        .unwrap();
        assert_eq!(early.outcome.status, RunStatus::Completed);
        assert!(early.outcome.records.iter().all(|r| r.outcome == "held"));
        assert!(
            early
                .outcome
                .records
                .iter()
                .all(|r| r.source_ref.starts_with(FILE_REF_PREFIX))
        );
        assert!(early.cursor_after.files.is_empty());
        assert!(list_staged_items(&conn, Some("unit-1")).unwrap().is_empty());
        let settled = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r2", later()),
            |_| Tier::Internal,
        )
        .unwrap();
        assert_eq!(outcome_of(&settled, "chat-export:muse:s1"), "accepted");
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 6);
    }

    /// Oracle: a secret-tier conversation is held as `secret-tier-held`,
    /// nothing of it stages, and its file stays out of the cursor so it
    /// is re-offered; its sibling stages once and then rejects as a
    /// duplicate.
    #[test]
    fn secret_tier_conversations_are_held_and_re_offered() {
        let dir = temp_dir("secret");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let now = later();
        let only_c2 = |s: &SessionRecord| {
            if s.session_id == "c2" {
                Tier::Secret
            } else {
                Tier::Internal
            }
        };
        let first = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", now),
            only_c2,
        )
        .unwrap();
        let c2 = first
            .outcome
            .records
            .iter()
            .find(|r| r.source_ref == "chat-export:claude:c2")
            .unwrap();
        assert_eq!(c2.outcome, "held");
        assert_eq!(c2.reason_code.as_deref(), Some("secret-tier-held"));
        assert_eq!(first.cursor_after.files.len(), 1);
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 4);
        let second = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r2", now),
            only_c2,
        )
        .unwrap();
        assert_eq!(outcome_of(&second, "chat-export:claude:c2"), "held");
        assert_eq!(outcome_of(&second, "chat-export:claude:c1"), "rejected");
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 4);
    }

    /// Oracle: the default classifier holds a conversation carrying a
    /// structure-backed secret.
    #[test]
    fn the_default_classifier_flags_secret_patterns() {
        let dir = temp_dir("classify");
        let claude = dir.join("claude");
        write_claude(
            &claude,
            "export-1",
            &[conversation(
                "c9",
                &[(
                    "human",
                    &format!("-----BEGIN {}PRIVATE KEY-----\nfixture", "EXAMPLE "),
                )],
            )],
        );
        let drops = [ChatsDrop {
            kind: ChatsDropKind::ClaudeExport,
            root: claude,
        }];
        let discovery = discover_chats(
            &drops,
            &ChatsCursor::default(),
            &HashSet::new(),
            later(),
            DEFAULT_SETTLE_SECS,
            classify_by_secret_patterns,
        )
        .unwrap();
        assert_eq!(discovery.candidates.len(), 1);
        assert!(discovery.candidates[0].facts.secret_tier);
    }

    /// Oracle: the dry run reports the filter's decisions and writes no
    /// runner state, no cursor and no staging rows.
    #[test]
    fn dry_run_writes_nothing() {
        let dir = temp_dir("dry");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let (lines, _) = dry_run_chats_sweep(
            &state,
            &drops,
            &ChatsCursor::default(),
            later(),
            DEFAULT_SETTLE_SECS,
            |_| Tier::Internal,
        )
        .unwrap();
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|line| line.decision == "accept"));
        assert!(!state.exists());
    }

    /// Oracle: a run stopped by a guardrail leaves the cursor where it
    /// was, so the next run re-reads the same files.
    #[test]
    fn cursor_does_not_move_when_the_run_does_not_complete() {
        let dir = temp_dir("guard");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let mut low = spec("r1", later());
        low.measurements.src_free_bytes = 0;
        let result = run_chats_sweep(&state, &drops, &mut conn, "unit-1", &low, |_| {
            Tier::Internal
        })
        .unwrap();
        assert_eq!(result.outcome.status, RunStatus::Aborted);
        assert_eq!(result.cursor_after, ChatsCursor::default());
        assert!(!state.join(CURSOR_FILE).exists());
        assert!(list_staged_items(&conn, Some("unit-1")).unwrap().is_empty());
    }

    /// Oracle: a file that vanishes retires nothing; it is reported gone
    /// and dropped from the cursor (no deletion by absence, #13607).
    #[test]
    fn a_vanished_file_is_reported_not_retired() {
        let dir = temp_dir("gone");
        let drops = fixture(&dir);
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let now = later();
        run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", now),
            |_| Tier::Internal,
        )
        .unwrap();
        fs::remove_dir_all(dir.join("muse")).unwrap();
        let next = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r2", now),
            |_| Tier::Internal,
        )
        .unwrap();
        assert_eq!(next.gone.len(), 1);
        assert!(next.gone[0].ends_with("s1.jsonl"));
        assert_eq!(next.cursor_after.files.len(), 1);
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 6);
    }

    /// Oracle: a torn `conversations.json` is a per-item failure, counted
    /// toward the dead-letter strikes, and never enters the cursor.
    #[test]
    fn an_unparseable_export_is_an_item_failure() {
        let dir = temp_dir("torn");
        let claude = dir.join("claude").join("export-1");
        fs::create_dir_all(&claude).unwrap();
        fs::write(claude.join("conversations.json"), "[{\"uuid\":").unwrap();
        let drops = [ChatsDrop {
            kind: ChatsDropKind::ClaudeExport,
            root: dir.join("claude"),
        }];
        let state = dir.join("state");
        let mut conn = stage_db(&dir);
        let result = run_chats_sweep(
            &state,
            &drops,
            &mut conn,
            "unit-1",
            &spec("r1", later()),
            |_| Tier::Internal,
        )
        .unwrap();
        assert_eq!(result.outcome.status, RunStatus::Completed);
        assert!(result.cursor_after.files.is_empty());
        let state_now = load_state(&state).unwrap();
        assert_eq!(state_now.failures.len(), 1);
    }

    /// Oracle: a cursor seeded with `since_unix` ignores files older than
    /// it, so a first run is not a backfill.
    #[test]
    fn since_unix_skips_older_files() {
        let dir = temp_dir("since");
        let drops = fixture(&dir);
        let cursor = ChatsCursor {
            since_unix: Some(i64::try_from(later()).unwrap()),
            ..ChatsCursor::default()
        };
        let discovery = discover_chats(
            &drops,
            &cursor,
            &HashSet::new(),
            later(),
            DEFAULT_SETTLE_SECS,
            |_| Tier::Internal,
        )
        .unwrap();
        assert!(discovery.candidates.is_empty());
        assert_eq!(discovery.unchanged, 2);
    }
}
