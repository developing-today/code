//! Codex CLI conversation-export adapter (#14162).
//!
//! Mirrors `adapt_codex` in the original `atlas-ingest.py` (there
//! labelled a template — format known, fully written): rollout files
//! live at `<root>/sessions/**/rollout-*.jsonl`; a line contributes when
//! its payload is a `message`, and the text is every content item's
//! `text` joined with newlines, regardless of the item's type. The
//! session id is the file stem; sessions carry no title or creation
//! time in this format.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::session_stage::{SessionMessage, SessionRecord, SessionStageReport, stage_session};

/// Read every Codex rollout under `root`, in sorted path order (the
/// Python adapter's recursive glob order). A root without `sessions/`
/// is an empty input.
pub fn parse_codex_root(root: &Path) -> Result<Vec<SessionRecord>> {
    let sessions = root.join("sessions");
    if !sessions.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    collect_rollouts(&sessions, &mut files)?;
    files.sort_by_key(|path| path.to_string_lossy().into_owned());

    let mut records = Vec::new();
    for path in files {
        let text = fs::read_to_string(&path).map_err(|error| {
            Error::backend(format!(
                "codex adapter: reading {}: {error}",
                path.display()
            ))
        })?;
        let mut messages = Vec::new();
        for line in text.lines() {
            // The Python adapter skips malformed lines.
            let Ok(record) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(payload) = record.get("payload") else {
                continue;
            };
            if payload.get("type").and_then(Value::as_str) != Some("message") {
                continue;
            }
            let text = payload
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
                .map(|item| item.get("text").and_then(Value::as_str).unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n");
            if !text.is_empty() {
                messages.push(SessionMessage {
                    role: payload
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    timestamp: record.get("timestamp").and_then(value_as_string),
                    text,
                });
            }
        }
        if !messages.is_empty() {
            records.push(SessionRecord {
                client: "codex".into(),
                session_id: path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                title: None,
                created_at: None,
                source_path: path.to_string_lossy().into_owned(),
                messages,
            });
        }
    }
    Ok(records)
}

/// Ingest a Codex root, staging each session in adapter order, each in
/// its own transaction.
pub fn ingest_codex_root(
    conn: &mut Connection,
    unit_id: &str,
    root: &Path,
    now: &str,
) -> Result<SessionStageReport> {
    let mut total = SessionStageReport::default();
    for mut session in parse_codex_root(root)? {
        session
            .messages
            .retain(|message| matches!(message.role.as_str(), "user" | "assistant" | "human"));
        add_report(&mut total, stage_session(conn, unit_id, &session, now)?);
    }
    Ok(total)
}

fn collect_rollouts(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = fs::read_dir(dir).map_err(|error| {
        Error::backend(format!("codex adapter: listing {}: {error}", dir.display()))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Error::backend(format!(
                "codex adapter: reading entry in {}: {error}",
                dir.display()
            ))
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_rollouts(&path, out)?;
        } else if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("rollout-"))
            && path.extension().is_some_and(|ext| ext == "jsonl")
        {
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
            "atlas-codex-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    /// Oracle: only message payloads stage; every content item's text
    /// joins regardless of item type; non-rollout files are ignored.
    #[test]
    fn codex_rollouts_stage_message_payloads() {
        let dir = temp_dir("basic");
        let day = dir.join("sessions/2026/01/01");
        fs::create_dir_all(&day).unwrap();
        fs::write(
            day.join("rollout-2026-01-01T00-00-00-abc.jsonl"),
            concat!(
                "{\"timestamp\":\"2026-01-01T00:00:00Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"do it\"}]}}\n",
                "{\"timestamp\":\"2026-01-01T00:00:30Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"reasoning\",\"content\":[{\"type\":\"text\",\"text\":\"not a message\"}]}}\n",
                "{\"timestamp\":\"2026-01-01T00:01:00Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"done\"},{\"type\":\"other\",\"text\":\"also kept\"}]}}\n"
            ),
        )
        .unwrap();
        fs::write(
            day.join("notes.jsonl"),
            "{\"payload\":{\"type\":\"message\"}}",
        )
        .unwrap();

        let records = parse_codex_root(&dir).unwrap();
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.client, "codex");
        assert_eq!(record.session_id, "rollout-2026-01-01T00-00-00-abc");
        assert_eq!(
            record.messages,
            vec![
                SessionMessage {
                    role: "user".into(),
                    timestamp: Some("2026-01-01T00:00:00Z".into()),
                    text: "do it".into(),
                },
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: Some("2026-01-01T00:01:00Z".into()),
                    text: "done\nalso kept".into(),
                }
            ]
        );

        let db_dir = temp_dir("db");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();
        let report = ingest_codex_root(&mut conn, "unit-1", &dir, "now").unwrap();
        assert_eq!(report.messages_staged, 2);
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 2);
        let replay = ingest_codex_root(&mut conn, "unit-1", &dir, "later").unwrap();
        assert_eq!(replay.messages_already_staged, 2);
    }

    #[test]
    fn missing_sessions_directory_is_an_empty_input() {
        let dir = temp_dir("empty");
        assert!(parse_codex_root(&dir).unwrap().is_empty());
    }
}
