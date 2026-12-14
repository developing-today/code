//! OpenCode conversation-export adapter (#14162).
//!
//! Mirrors `adapt_opencode` in the original `atlas-ingest.py`. OpenCode
//! stores live under `<root>/opencode.db` (SQLite) or the older
//! `<root>/storage/session|message/*.json` layout; OpenChamber is a UI
//! over the same store, so this one adapter covers both.
//!
//! Two SQLite table generations exist in the wild: OpenCode 2.0 migrated
//! storage from `session`/`message`/`part` to
//! `session_v2`/`session_message` in the same file. When the v2 tables
//! are present they are authoritative, and the legacy tables are read
//! only for session ids the v2 parse left with no text. Only `type=text`
//! parts are staged; reasoning/tool/step parts and event rows are
//! counted in the Python adapter and skipped here.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::session_stage::{SessionMessage, SessionRecord, SessionStageReport, stage_session};

/// Format epoch milliseconds as ISO-8601 UTC, exactly as Python's
/// `datetime.fromtimestamp(ms / 1000, timezone.utc).isoformat()` renders
/// it: no fractional part when the millisecond remainder is zero, six
/// fractional digits otherwise.
pub fn ms_iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let rem_ms = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let base = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    );
    if rem_ms == 0 {
        format!("{base}+00:00")
    } else {
        format!("{base}.{:06}+00:00", rem_ms * 1000)
    }
}

/// Days since the Unix epoch → (year, month, day), Howard Hinnant's
/// civil-from-days algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Read every session in an `opencode.db` (read-only), in the Python
/// adapter's order: v2 sessions by `time_created` when the v2 tables
/// exist, then legacy sessions the v2 parse left textless; otherwise
/// legacy sessions only.
pub fn parse_opencode_db(db_path: &Path) -> Result<Vec<SessionRecord>> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(
        |error| {
            Error::backend(format!(
                "opencode adapter: opening {}: {error}",
                db_path.display()
            ))
        },
    )?;
    let tables = table_names(&conn)?;
    let source_path = db_path.to_string_lossy().into_owned();
    let mut records = Vec::new();

    if tables.iter().any(|name| name == "session_v2")
        && tables.iter().any(|name| name == "session_message")
    {
        let mut yielded: Vec<String> = Vec::new();
        for (sid, title, created_ms) in
            query_sessions(&conn, "session_v2").map_err(|e| db_error(db_path, e))?
        {
            let messages = v2_messages(&conn, &sid).map_err(|e| db_error(db_path, e))?;
            if !messages.is_empty() {
                yielded.push(sid.clone());
                records.push(SessionRecord {
                    client: "opencode".into(),
                    session_id: sid,
                    title,
                    created_at: created_ms.map(ms_iso),
                    source_path: source_path.clone(),
                    messages,
                });
            }
        }
        if tables.iter().any(|name| name == "session") {
            for (sid, title, created_ms) in
                query_sessions(&conn, "session").map_err(|e| db_error(db_path, e))?
            {
                if yielded.contains(&sid) {
                    continue;
                }
                let messages = legacy_messages(&conn, &sid).map_err(|e| db_error(db_path, e))?;
                if !messages.is_empty() {
                    records.push(SessionRecord {
                        client: "opencode".into(),
                        session_id: sid,
                        title,
                        created_at: created_ms.map(ms_iso),
                        source_path: source_path.clone(),
                        messages,
                    });
                }
            }
        }
        return Ok(records);
    }

    for (sid, title, created_ms) in
        query_sessions(&conn, "session").map_err(|e| db_error(db_path, e))?
    {
        let messages = legacy_messages(&conn, &sid).map_err(|e| db_error(db_path, e))?;
        if !messages.is_empty() {
            records.push(SessionRecord {
                client: "opencode".into(),
                session_id: sid,
                title,
                created_at: created_ms.map(ms_iso),
                source_path: source_path.clone(),
                messages,
            });
        }
    }
    Ok(records)
}

/// Read the JSON storage layout: `storage/session/**/*.json` session
/// files (recursive, sorted), each with its messages under
/// `storage/message/<session-id>/*.json` (sorted).
pub fn parse_opencode_storage(root: &Path) -> Result<Vec<SessionRecord>> {
    let ses_dir = root.join("storage/session");
    let msg_root = root.join("storage/message");
    if !ses_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut session_files = Vec::new();
    collect_json_files(&ses_dir, &mut session_files)?;
    session_files.sort();

    let mut records = Vec::new();
    for spath in session_files {
        let bytes = fs::read(&spath).map_err(|error| {
            Error::backend(format!(
                "opencode adapter: reading {}: {error}",
                spath.display()
            ))
        })?;
        let session: Value = serde_json::from_slice(&bytes).map_err(|error| {
            Error::backend(format!(
                "opencode adapter: parsing {}: {error}",
                spath.display()
            ))
        })?;
        let Some(sid) = session.get("id").and_then(Value::as_str) else {
            continue;
        };
        let mut messages = Vec::new();
        let msg_dir = msg_root.join(sid);
        if msg_dir.is_dir() {
            let mut message_files: Vec<PathBuf> = Vec::new();
            let entries = fs::read_dir(&msg_dir).map_err(|error| {
                Error::backend(format!(
                    "opencode adapter: listing {}: {error}",
                    msg_dir.display()
                ))
            })?;
            for entry in entries {
                let entry = entry.map_err(|error| {
                    Error::backend(format!(
                        "opencode adapter: reading entry in {}: {error}",
                        msg_dir.display()
                    ))
                })?;
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "json") && path.is_file() {
                    message_files.push(path);
                }
            }
            message_files.sort();
            for mpath in message_files {
                let mbytes = fs::read(&mpath).map_err(|error| {
                    Error::backend(format!(
                        "opencode adapter: reading {}: {error}",
                        mpath.display()
                    ))
                })?;
                let message: Value = serde_json::from_slice(&mbytes).map_err(|error| {
                    Error::backend(format!(
                        "opencode adapter: parsing {}: {error}",
                        mpath.display()
                    ))
                })?;
                let parts = message.get("parts").and_then(Value::as_array);
                let text = parts
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object)
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                    .map(|part| part.get("text").and_then(Value::as_str).unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.is_empty() {
                    messages.push(SessionMessage {
                        role: message
                            .get("role")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        timestamp: message
                            .get("time")
                            .and_then(|time| time.get("created"))
                            .and_then(value_as_string),
                        text,
                    });
                }
            }
        }
        if !messages.is_empty() {
            records.push(SessionRecord {
                client: "opencode".into(),
                session_id: sid.to_string(),
                title: session
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                created_at: session
                    .get("time")
                    .and_then(|time| time.get("created"))
                    .and_then(value_as_string),
                source_path: spath.to_string_lossy().into_owned(),
                messages,
            });
        }
    }
    Ok(records)
}

/// Ingest an OpenCode root: the SQLite store when `opencode.db` exists,
/// otherwise the JSON storage layout (whose absence is an empty input).
/// Sessions stage in adapter order, each in its own transaction.
pub fn ingest_opencode_root(
    conn: &mut Connection,
    unit_id: &str,
    root: &Path,
    now: &str,
) -> Result<SessionStageReport> {
    let db_path = root.join("opencode.db");
    let parsed = if db_path.exists() {
        parse_opencode_db(&db_path)?
    } else {
        parse_opencode_storage(root)?
    };
    let mut total = SessionStageReport::default();
    for mut session in parsed {
        // The Python ingest driver applies KEEP_ROLES before store_session
        // enumerates messages. Preserve that order for identical IDs.
        session
            .messages
            .retain(|message| matches!(message.role.as_str(), "user" | "assistant" | "human"));
        add_report(&mut total, stage_session(conn, unit_id, &session, now)?);
    }
    Ok(total)
}

fn table_names(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .map_err(|e| Error::backend(format!("opencode adapter: listing tables: {e}")))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| Error::backend(format!("opencode adapter: listing tables: {e}")))?;
    let mut names = Vec::new();
    for row in rows {
        names.push(
            row.map_err(|e| Error::backend(format!("opencode adapter: listing tables: {e}")))?,
        );
    }
    Ok(names)
}

fn query_sessions(
    conn: &Connection,
    table: &str,
) -> std::result::Result<Vec<(String, Option<String>, Option<i64>)>, rusqlite::Error> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, title, time_created FROM {table} ORDER BY time_created"
    ))?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<i64>>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// v2 messages for one session: user rows carry `{text}`; assistant rows
/// carry `{content: [parts]}` of which only `type=text` parts stage. All
/// other row types are events — counted in Python, skipped here.
pub(crate) fn v2_messages(
    conn: &Connection,
    sid: &str,
) -> std::result::Result<Vec<SessionMessage>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT type, time_created, data FROM session_message WHERE session_id = ?1 ORDER BY seq",
    )?;
    let rows = stmt.query_map([sid], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<i64>>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut messages = Vec::new();
    for row in rows {
        let (row_type, created_ms, data) = row?;
        let Ok(parsed) = serde_json::from_str::<Value>(data.as_deref().unwrap_or_default()) else {
            continue;
        };
        let timestamp = created_ms.map(ms_iso);
        match row_type.as_deref() {
            Some("user") => {
                let text = parsed
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if !text.is_empty() {
                    messages.push(SessionMessage {
                        role: "user".into(),
                        timestamp,
                        text,
                    });
                }
            }
            Some("assistant") => {
                let parts = parsed.get("content").and_then(Value::as_array);
                let text = parts
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object)
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_string();
                if !text.is_empty() {
                    messages.push(SessionMessage {
                        role: "assistant".into(),
                        timestamp,
                        text,
                    });
                }
            }
            _ => {}
        }
    }
    Ok(messages)
}

/// Legacy messages for one session: parts joined per message in row
/// order; only `type=text` parts with text contribute.
fn legacy_messages(
    conn: &Connection,
    sid: &str,
) -> std::result::Result<Vec<SessionMessage>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT m.id, m.time_created, m.data, p.data FROM message m \
         LEFT JOIN part p ON p.message_id = m.id WHERE m.session_id = ?1 \
         ORDER BY m.time_created, m.id, p.time_created, p.id",
    )?;
    let rows = stmt.query_map([sid], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<i64>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut messages = Vec::new();
    let mut current: Option<(String, SessionMessage, Vec<String>)> = None;
    let flush = |current: &mut Option<(String, SessionMessage, Vec<String>)>,
                 messages: &mut Vec<SessionMessage>| {
        if let Some((_, mut message, parts)) = current.take() {
            let text = parts.join("\n").trim().to_string();
            if !text.is_empty() {
                message.text = text;
                messages.push(message);
            }
        }
    };
    for row in rows {
        let (mid, created_ms, message_data, part_data) = row?;
        if current.as_ref().map(|(id, _, _)| id.as_str()) != Some(mid.as_str()) {
            flush(&mut current, &mut messages);
            let role = message_data
                .as_deref()
                .and_then(|data| serde_json::from_str::<Value>(data).ok())
                .and_then(|parsed| {
                    parsed
                        .get("role")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_default();
            current = Some((
                mid,
                SessionMessage {
                    role,
                    timestamp: created_ms.map(ms_iso),
                    text: String::new(),
                },
                Vec::new(),
            ));
        }
        if let Some(part_data) = part_data
            && let Ok(part) = serde_json::from_str::<Value>(&part_data)
            && part.get("type").and_then(Value::as_str) == Some("text")
            && let Some(text) = part.get("text").and_then(Value::as_str)
            && !text.is_empty()
            && let Some((_, _, parts)) = &mut current
        {
            parts.push(text.to_string());
        }
    }
    flush(&mut current, &mut messages);
    Ok(messages)
}

fn db_error(db_path: &Path, error: rusqlite::Error) -> Error {
    Error::backend(format!(
        "opencode adapter: querying {}: {error}",
        db_path.display()
    ))
}

fn collect_json_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = fs::read_dir(dir).map_err(|error| {
        Error::backend(format!(
            "opencode adapter: listing {}: {error}",
            dir.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Error::backend(format!(
                "opencode adapter: reading entry in {}: {error}",
                dir.display()
            ))
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_json_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "json") {
            out.push(path);
        }
    }
    Ok(())
}

fn value_as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn add_report(total: &mut SessionStageReport, next: SessionStageReport) {
    total.messages_staged += next.messages_staged;
    total.messages_skipped += next.messages_skipped;
    total.messages_already_staged += next.messages_already_staged;
    total.chunks_staged += next.chunks_staged;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{list_staged_items, provision_staging_db};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-opencode-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    /// Oracle: Python's `datetime.fromtimestamp(ms/1000, utc).isoformat()`
    /// — no fraction at whole seconds, six digits otherwise.
    #[test]
    fn ms_iso_matches_python_isoformat() {
        assert_eq!(ms_iso(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(ms_iso(1_700_000_000_000), "2023-11-14T22:13:20+00:00");
        assert_eq!(
            ms_iso(1_700_000_000_123),
            "2023-11-14T22:13:20.123000+00:00"
        );
        assert_eq!(ms_iso(-1), "1969-12-31T23:59:59.999000+00:00");
    }

    fn create_db(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join("opencode.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(script).unwrap();
        path
    }

    /// Oracle: the legacy layout — messages stage in time order from
    /// `type=text` parts only; a message with no text parts yields no
    /// session entry.
    #[test]
    fn legacy_sqlite_layout_stages_text_parts() {
        let dir = temp_dir("legacy");
        let db = create_db(
            &dir,
            "CREATE TABLE session (id TEXT, title TEXT, time_created INTEGER);
             CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
             CREATE TABLE part (id TEXT, message_id TEXT, time_created INTEGER, data TEXT);
             INSERT INTO session VALUES ('s1', 'Legacy chat', 1700000000000);
             INSERT INTO message VALUES ('m1', 's1', 1700000001000, '{\"role\":\"user\"}');
             INSERT INTO part VALUES ('p1', 'm1', 1, '{\"type\":\"text\",\"text\":\"hello\"}');
             INSERT INTO part VALUES ('p2', 'm1', 2, '{\"type\":\"reasoning\",\"text\":\"hidden\"}');
             INSERT INTO part VALUES ('p3', 'm1', 3, '{\"type\":\"text\",\"text\":\"world\"}');
             INSERT INTO message VALUES ('m2', 's1', 1700000002000, '{\"role\":\"assistant\"}');
             INSERT INTO part VALUES ('p4', 'm2', 1, '{\"type\":\"tool\",\"text\":\"ignored\"}');",
        );
        let records = parse_opencode_db(&db).unwrap();
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.client, "opencode");
        assert_eq!(record.session_id, "s1");
        assert_eq!(record.title.as_deref(), Some("Legacy chat"));
        assert_eq!(
            record.created_at.as_deref(),
            Some("2023-11-14T22:13:20+00:00")
        );
        assert_eq!(
            record.messages,
            vec![SessionMessage {
                role: "user".into(),
                timestamp: Some("2023-11-14T22:13:21+00:00".into()),
                text: "hello\nworld".into(),
            }]
        );
    }

    /// Oracle: the v2 layout is authoritative — v2 sessions stage from
    /// session_message (events skipped), and the legacy tables are read
    /// only for session ids v2 left textless.
    #[test]
    fn v2_sqlite_layout_wins_with_legacy_fallback_for_unmigrated_ids() {
        let dir = temp_dir("v2");
        let db = create_db(
            &dir,
            "CREATE TABLE session_v2 (id TEXT, title TEXT, time_created INTEGER);
             CREATE TABLE session_message (session_id TEXT, type TEXT, time_created INTEGER, data TEXT, seq INTEGER);
             CREATE TABLE session (id TEXT, title TEXT, time_created INTEGER);
             CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
             CREATE TABLE part (id TEXT, message_id TEXT, time_created INTEGER, data TEXT);
             INSERT INTO session_v2 VALUES ('s2', 'V2 chat', 1700000100000);
             INSERT INTO session_message VALUES ('s2', 'user', 1700000101000, '{\"text\":\"question\"}', 1);
             INSERT INTO session_message VALUES ('s2', 'synthetic', 1700000102000, '{}', 2);
             INSERT INTO session_message VALUES ('s2', 'assistant', 1700000103000, '{\"content\":[{\"type\":\"text\",\"text\":\"answer\"},{\"type\":\"step\",\"text\":\"ignored\"}]}', 3);
             INSERT INTO session VALUES ('s2', 'V2 chat (stale legacy copy)', 1700000100000);
             INSERT INTO message VALUES ('mx', 's2', 1700000101000, '{\"role\":\"user\"}');
             INSERT INTO part VALUES ('px', 'mx', 1, '{\"type\":\"text\",\"text\":\"STALE\"}');
             INSERT INTO session VALUES ('s1', 'Unmigrated', 1700000000000);
             INSERT INTO message VALUES ('m1', 's1', 1700000001000, '{\"role\":\"user\"}');
             INSERT INTO part VALUES ('p1', 'm1', 1, '{\"type\":\"text\",\"text\":\"from legacy\"}');",
        );
        let records = parse_opencode_db(&db).unwrap();
        assert_eq!(records.len(), 2);
        // v2 sessions come first (v2 pass precedes the legacy fallback).
        assert_eq!(records[0].session_id, "s2");
        assert_eq!(records[0].title.as_deref(), Some("V2 chat"));
        assert_eq!(
            records[0].messages,
            vec![
                SessionMessage {
                    role: "user".into(),
                    timestamp: Some("2023-11-14T22:15:01+00:00".into()),
                    text: "question".into(),
                },
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: Some("2023-11-14T22:15:03+00:00".into()),
                    text: "answer".into(),
                }
            ]
        );
        assert_eq!(records[1].session_id, "s1");
        assert_eq!(records[1].messages[0].text, "from legacy");
    }

    /// Oracle: the JSON storage layout — session files are found
    /// recursively, messages come from storage/message/<id>, and the
    /// session file is the recorded source.
    #[test]
    fn json_storage_layout_stages_sessions_and_replay_is_idempotent() {
        let dir = temp_dir("json");
        let ses = dir.join("storage/session/proj");
        fs::create_dir_all(&ses).unwrap();
        fs::write(
            ses.join("s1.json"),
            serde_json::json!({"id": "s1", "title": "Stored chat", "time": {"created": 1700000000000i64}}).to_string(),
        )
        .unwrap();
        let msgs = dir.join("storage/message/s1");
        fs::create_dir_all(&msgs).unwrap();
        fs::write(
            msgs.join("m1.json"),
            serde_json::json!({"role": "user", "time": {"created": 1700000001000i64}, "parts": [{"type": "text", "text": "stored hello"}, {"type": "file", "text": "ignored"}]}).to_string(),
        )
        .unwrap();

        let records = parse_opencode_storage(&dir).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].session_id, "s1");
        assert_eq!(records[0].messages[0].text, "stored hello");
        assert_eq!(
            records[0].source_path,
            ses.join("s1.json").to_string_lossy()
        );

        let db_dir = temp_dir("db");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();
        let report = ingest_opencode_root(&mut conn, "unit-1", &dir, "ingested").unwrap();
        assert_eq!(report.messages_staged, 1);
        let items = list_staged_items(&conn, Some("unit-1")).unwrap();
        assert_eq!(items[0].text, "stored hello");
        let replay = ingest_opencode_root(&mut conn, "unit-1", &dir, "later").unwrap();
        assert_eq!(replay.messages_already_staged, 1);
    }

    #[test]
    fn empty_root_is_an_empty_input() {
        // Oracle: no opencode.db and no storage/session — nothing parsed.
        let dir = temp_dir("empty");
        let mut conn = Connection::open_in_memory().unwrap();
        let report = ingest_opencode_root(&mut conn, "unit-1", &dir, "now").unwrap();
        assert_eq!(report, SessionStageReport::default());
    }
}
