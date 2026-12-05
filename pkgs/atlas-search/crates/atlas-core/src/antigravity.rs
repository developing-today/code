//! Google Antigravity (agy CLI layout) conversation-export adapter
//! (#14162).
//!
//! Mirrors `adapt_antigravity` and `_agy_titles` in the original
//! `atlas-ingest.py`: conversations live under `<root>/brain/<uuid>/`
//! with plain-JSONL step transcripts at
//! `.system_generated/logs/transcript_full.jsonl`. USER_INPUT steps are
//! staged as user messages (request text lifted out of the
//! `<USER_REQUEST>` wrapper) and PLANNER_RESPONSE steps as assistant
//! messages; every other step type is counted, not staged. Titles come
//! from a schema-less protobuf walk of `agyhub_summaries_proto.pb` and
//! are best-effort provenance only. Brain layouts without transcripts
//! (including IDE-era `.pb` stores) are inventory-only.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::session_stage::{SessionMessage, SessionRecord, SessionStageReport, stage_session};

const TRANSCRIPT_RELPATH: &str = ".system_generated/logs/transcript_full.jsonl";

/// Parse one brain conversation's transcript JSONL. Malformed lines are
/// ignored; records are ordered by `step_index` (missing counts as 0,
/// stable for ties), matching the Python adapter. Returns `None` when no
/// step is stageable.
pub fn parse_antigravity_transcript(
    session_id: &str,
    title: Option<String>,
    source_path: &Path,
    bytes: &[u8],
) -> Option<SessionRecord> {
    let decoded = String::from_utf8_lossy(bytes);
    let mut records: Vec<Value> = Vec::new();
    for line in decoded.lines() {
        if let Ok(record) = serde_json::from_str::<Value>(line)
            && record.is_object()
        {
            records.push(record);
        }
    }
    records.sort_by(|a, b| {
        let key = |record: &Value| {
            record
                .get("step_index")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
        };
        key(a).total_cmp(&key(b))
    });

    let mut messages = Vec::new();
    for record in &records {
        let content = record
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let timestamp = record.get("created_at").and_then(value_as_string);
        match record.get("type").and_then(Value::as_str) {
            Some("USER_INPUT") => {
                let text = user_request_text(&content);
                if !text.is_empty() {
                    messages.push(SessionMessage {
                        role: "user".into(),
                        timestamp,
                        text,
                    });
                }
            }
            Some("PLANNER_RESPONSE") => {
                if !content.is_empty() {
                    messages.push(SessionMessage {
                        role: "assistant".into(),
                        timestamp,
                        text: content,
                    });
                }
            }
            _ => {}
        }
    }

    if messages.is_empty() {
        return None;
    }
    Some(SessionRecord {
        client: "antigravity".into(),
        session_id: session_id.to_string(),
        title,
        created_at: messages[0].timestamp.clone(),
        source_path: source_path.to_string_lossy().into_owned(),
        messages,
    })
}

/// The `<USER_REQUEST>` payload of a USER_INPUT step, or the whole
/// content when the wrapper is absent — the Python adapter's
/// non-greedy regex search, with the wrapper-adjacent whitespace the
/// pattern's `\s*` anchors exclude.
fn user_request_text(content: &str) -> String {
    if let Some(open) = content.find("<USER_REQUEST>") {
        let rest = &content[open + "<USER_REQUEST>".len()..];
        if let Some(close) = rest.find("</USER_REQUEST>") {
            return rest[..close].trim().to_string();
        }
    }
    content.trim().to_string()
}

/// Conversation titles from `agyhub_summaries_proto.pb`: each top-level
/// length-delimited field is walked for strings; the first UUID-shaped
/// string keys the entry and the first plausible title string is its
/// value. Best-effort: a missing file yields no titles, and no title
/// ever blocks ingest.
pub fn antigravity_titles(root: &Path) -> Result<Vec<(String, Option<String>)>> {
    let pb_path = root.join("agyhub_summaries_proto.pb");
    let bytes = match fs::read(&pb_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(Error::backend(format!(
                "antigravity adapter: reading {}: {error}",
                pb_path.display()
            )));
        }
    };
    let mut titles = Vec::new();
    for (_field, wire_type, value) in pb_fields(&bytes) {
        if wire_type != 2 {
            continue;
        }
        let strings = pb_strings(value, 0);
        let uuids: Vec<&str> = strings
            .iter()
            .map(|s| s.trim().trim_matches('"'))
            .filter(|s| is_uuid(s))
            .collect();
        if uuids.is_empty() {
            continue;
        }
        let title = strings
            .iter()
            .find(|s| {
                !is_uuid(s.trim().trim_matches('"'))
                    && !s.contains("://")
                    && !s.starts_with("file:")
                    && !s.contains('/')
                    && s.chars().count() < 120
            })
            .cloned();
        titles.push((uuids[0].to_string(), title));
    }
    Ok(titles)
}

fn is_uuid(candidate: &str) -> bool {
    let bytes = candidate.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => *byte == b'-',
        _ => byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase(),
    })
}

/// Minimal protobuf wire walk, mirroring `_pb_fields`: yields
/// (field_no, wire_type, value bytes) and stops at the first malformed
/// or unsupported element.
fn pb_fields(buf: &[u8]) -> Vec<(u64, u64, &[u8])> {
    fn varint(buf: &[u8], mut index: usize) -> Option<(u64, usize)> {
        let mut shift = 0u32;
        let mut value = 0u64;
        loop {
            let byte = *buf.get(index)?;
            index += 1;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Some((value, index));
            }
            shift += 7;
            if shift >= 64 {
                return None;
            }
        }
    }

    let mut fields = Vec::new();
    let mut index = 0usize;
    while index < buf.len() {
        let Some((tag, next)) = varint(buf, index) else {
            break;
        };
        index = next;
        let (field_no, wire_type) = (tag >> 3, tag & 7);
        if field_no == 0 {
            break;
        }
        match wire_type {
            0 => {
                // Varint values are not byte slices; callers only read
                // length-delimited fields, so the value is not carried.
                let Some((_value, next)) = varint(buf, index) else {
                    break;
                };
                index = next;
                fields.push((field_no, wire_type, &buf[0..0]));
            }
            2 => {
                let Some((len, next)) = varint(buf, index) else {
                    break;
                };
                index = next;
                let len = len as usize;
                if index + len > buf.len() {
                    break;
                }
                fields.push((field_no, wire_type, &buf[index..index + len]));
                index += len;
            }
            5 => {
                if index + 4 > buf.len() {
                    break;
                }
                fields.push((field_no, wire_type, &buf[index..index + 4]));
                index += 4;
            }
            1 => {
                if index + 8 > buf.len() {
                    break;
                }
                fields.push((field_no, wire_type, &buf[index..index + 8]));
                index += 8;
            }
            _ => break,
        }
    }
    fields
}

/// Printable strings inside a protobuf payload, mirroring `_pb_strings`:
/// a length-delimited field that decodes as UTF-8 with at least two
/// printable characters is a string; anything else is recursed into, to
/// depth 3.
fn pb_strings(buf: &[u8], depth: usize) -> Vec<String> {
    let mut out = Vec::new();
    for (_field, wire_type, value) in pb_fields(buf) {
        if wire_type != 2 {
            continue;
        }
        if let Ok(text) = std::str::from_utf8(value)
            && text.chars().count() >= 2
            && text
                .chars()
                .all(|c| (c as u32) >= 32 || c == '\n' || c == '\t')
        {
            out.push(text.to_string());
            continue;
        }
        if depth < 3 {
            out.extend(pb_strings(value, depth + 1));
        }
    }
    out
}

/// Ingest an Antigravity root. A nonexistent root, or one without a
/// `brain/` directory, is an empty input (inventory only), matching the
/// Python adapter. Conversations stage in sorted brain-directory order,
/// each in its own transaction.
pub fn ingest_antigravity_root(
    conn: &mut Connection,
    unit_id: &str,
    root: &Path,
    now: &str,
) -> Result<SessionStageReport> {
    let mut total = SessionStageReport::default();
    if !root.exists() {
        return Ok(total);
    }
    let brain = root.join("brain");
    if !brain.is_dir() {
        return Ok(total);
    }
    let titles = antigravity_titles(root)?;

    let mut dirs: Vec<PathBuf> = Vec::new();
    let entries = fs::read_dir(&brain).map_err(|error| {
        Error::backend(format!(
            "antigravity adapter: listing {}: {error}",
            brain.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Error::backend(format!(
                "antigravity adapter: reading entry in {}: {error}",
                brain.display()
            ))
        })?;
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.sort();

    for dir in dirs {
        let transcript = dir.join(TRANSCRIPT_RELPATH);
        if !transcript.exists() {
            continue;
        }
        let bytes = fs::read(&transcript).map_err(|error| {
            Error::backend(format!(
                "antigravity adapter: reading {}: {error}",
                transcript.display()
            ))
        })?;
        let session_id = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = titles
            .iter()
            .find(|(uuid, _)| *uuid == session_id)
            .and_then(|(_, title)| title.clone());
        if let Some(mut session) =
            parse_antigravity_transcript(&session_id, title, &transcript, &bytes)
        {
            // The Python ingest driver applies KEEP_ROLES before
            // store_session enumerates messages. Preserve that order for
            // identical IDs.
            session
                .messages
                .retain(|message| matches!(message.role.as_str(), "user" | "assistant" | "human"));
            add_report(&mut total, stage_session(conn, unit_id, &session, now)?);
        }
    }
    Ok(total)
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
            "atlas-antigravity-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    fn varint(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (value & 0x7F) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    fn len_field(field_no: u64, payload: &[u8]) -> Vec<u8> {
        let mut out = varint((field_no << 3) | 2);
        out.extend(varint(payload.len() as u64));
        out.extend(payload);
        out
    }

    const UUID: &str = "123e4567-e89b-12d3-a456-426614174000";

    fn summaries_pb() -> Vec<u8> {
        let mut inner = len_field(1, UUID.as_bytes());
        inner.extend(len_field(2, b"Fix the widget"));
        inner.extend(len_field(3, b"file:///brain/ignored"));
        len_field(1, &inner)
    }

    fn transcript_jsonl() -> String {
        [
            serde_json::json!({"step_index": 2, "type": "PLANNER_RESPONSE", "created_at": "t2", "content": "Done."}),
            serde_json::json!({"step_index": 0, "type": "USER_INPUT", "created_at": "t0", "content": "<USER_REQUEST>\nFix the widget please\n</USER_REQUEST>"}),
            serde_json::json!({"step_index": 1, "type": "GENERIC", "created_at": "t1", "content": "tool output"}),
            serde_json::json!({"step_index": 3, "type": "PLANNER_RESPONSE", "created_at": "t3", "content": "   "}),
            serde_json::json!({"step_index": 4, "type": "USER_INPUT", "created_at": "t4", "content": "plain follow-up"}),
        ]
        .iter()
        .map(|record| record.to_string())
        .collect::<Vec<_>>()
        .join("\n")
    }

    /// Oracle: `_agy_titles` — the UUID-shaped string keys the entry and
    /// the first plausible title string (no URLs, no paths) is the title.
    #[test]
    fn titles_come_from_the_schema_less_protobuf_walk() {
        let dir = temp_dir("titles");
        fs::write(dir.join("agyhub_summaries_proto.pb"), summaries_pb()).unwrap();
        let titles = antigravity_titles(&dir).unwrap();
        assert_eq!(
            titles,
            vec![(UUID.to_string(), Some("Fix the widget".to_string()))]
        );
        // Missing file: no titles, no error.
        let empty = temp_dir("notitles");
        assert!(antigravity_titles(&empty).unwrap().is_empty());
    }

    /// Oracle: `adapt_antigravity` — steps stage in step_index order,
    /// USER_INPUT text is lifted out of the wrapper, other step types and
    /// empty planner responses are not staged, and the session's
    /// created_at is its first kept message's timestamp.
    #[test]
    fn transcript_stages_kept_steps_in_step_order() {
        let record = parse_antigravity_transcript(
            UUID,
            Some("Fix the widget".into()),
            Path::new("/root/brain/x/.system_generated/logs/transcript_full.jsonl"),
            transcript_jsonl().as_bytes(),
        )
        .expect("record");
        assert_eq!(record.client, "antigravity");
        assert_eq!(record.session_id, UUID);
        assert_eq!(record.title.as_deref(), Some("Fix the widget"));
        assert_eq!(record.created_at.as_deref(), Some("t0"));
        assert_eq!(
            record.messages,
            vec![
                SessionMessage {
                    role: "user".into(),
                    timestamp: Some("t0".into()),
                    text: "Fix the widget please".into(),
                },
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: Some("t2".into()),
                    text: "Done.".into(),
                },
                SessionMessage {
                    role: "user".into(),
                    timestamp: Some("t4".into()),
                    text: "plain follow-up".into(),
                }
            ]
        );
    }

    /// Oracle: the root driver walks brain directories in sorted order,
    /// skips directories without transcripts, and titles sessions from
    /// the summaries file; replaying stages nothing twice.
    #[test]
    fn ingests_brain_directories_with_titles_and_replay_idempotence() {
        let dir = temp_dir("root");
        let convo = dir.join(format!("brain/{UUID}/.system_generated/logs"));
        fs::create_dir_all(&convo).unwrap();
        fs::write(convo.join("transcript_full.jsonl"), transcript_jsonl()).unwrap();
        fs::create_dir_all(dir.join("brain/no-transcript-here")).unwrap();
        fs::write(dir.join("agyhub_summaries_proto.pb"), summaries_pb()).unwrap();

        let db_dir = temp_dir("db");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();
        let report = ingest_antigravity_root(&mut conn, "unit-1", &dir, "ingested").unwrap();
        assert_eq!(report.messages_staged, 3);
        let items = list_staged_items(&conn, Some("unit-1")).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].text, "Fix the widget please");
        let meta: Value = serde_json::from_str(items[0].meta.as_deref().unwrap()).unwrap();
        assert_eq!(meta["schema_version"], 1);
        assert_eq!(meta["extras"]["client"], "antigravity");
        assert_eq!(meta["extras"]["session_id"], UUID);
        assert_eq!(meta["extras"]["session_title"], "Fix the widget");

        let replay = ingest_antigravity_root(&mut conn, "unit-1", &dir, "later").unwrap();
        assert_eq!(replay.messages_already_staged, 3);
        assert_eq!(replay.messages_staged, 0);
    }

    #[test]
    fn missing_root_and_missing_brain_are_empty_inputs() {
        // Oracle: Python returns without yielding for a missing root or a
        // root with no brain/ directory (inventory only).
        let mut conn = Connection::open_in_memory().unwrap();
        let missing = temp_dir("missing").join("no-root");
        assert_eq!(
            ingest_antigravity_root(&mut conn, "unit-1", &missing, "now").unwrap(),
            SessionStageReport::default()
        );
        let bare = temp_dir("bare");
        assert_eq!(
            ingest_antigravity_root(&mut conn, "unit-1", &bare, "now").unwrap(),
            SessionStageReport::default()
        );
    }
}
