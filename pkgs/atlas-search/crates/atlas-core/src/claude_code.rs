//! Claude Code conversation-export adapter (#14162).
//!
//! Mirrors `adapt_claude_code` in the original `atlas-ingest.py` (there
//! labelled a template — format known, fully written): session files
//! live at `<root>/projects/<project>/<session>.jsonl`; each line is a
//! record whose `message.content` is a string or a list of blocks, of
//! which only `type=text` blocks contribute. The role is the message's
//! own role, falling back to the record type. Sessions carry no title
//! or creation time in this format.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::session_stage::{SessionMessage, SessionRecord, SessionStageReport, stage_session};

/// Read every Claude Code session under `root`, in sorted path order
/// (the Python adapter's glob order). A root without `projects/` is an
/// empty input.
pub fn parse_claude_code_root(root: &Path) -> Result<Vec<SessionRecord>> {
    let projects = root.join("projects");
    if !projects.is_dir() {
        return Ok(Vec::new());
    }
    let mut files: Vec<PathBuf> = Vec::new();
    let project_dirs = fs::read_dir(&projects).map_err(|error| {
        Error::backend(format!(
            "claude-code adapter: listing {}: {error}",
            projects.display()
        ))
    })?;
    for project in project_dirs {
        let project = project.map_err(|error| {
            Error::backend(format!(
                "claude-code adapter: reading entry in {}: {error}",
                projects.display()
            ))
        })?;
        let project_path = project.path();
        if !project_path.is_dir() {
            continue;
        }
        let entries = fs::read_dir(&project_path).map_err(|error| {
            Error::backend(format!(
                "claude-code adapter: listing {}: {error}",
                project_path.display()
            ))
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                Error::backend(format!(
                    "claude-code adapter: reading entry in {}: {error}",
                    project_path.display()
                ))
            })?;
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
                files.push(path);
            }
        }
    }
    files.sort_by_key(|path| path.to_string_lossy().into_owned());

    let mut records = Vec::new();
    for path in files {
        let text = fs::read_to_string(&path).map_err(|error| {
            Error::backend(format!(
                "claude-code adapter: reading {}: {error}",
                path.display()
            ))
        })?;
        let mut messages = Vec::new();
        for line in text.lines() {
            // The Python adapter skips malformed lines.
            let Ok(record) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let message = record.get("message");
            let content = message.and_then(|m| m.get("content"));
            let text = match content {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(blocks)) => blocks
                    .iter()
                    .filter_map(Value::as_object)
                    .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                    .map(|block| {
                        block
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            if !text.is_empty() {
                let role = message
                    .and_then(|m| m.get("role"))
                    .and_then(Value::as_str)
                    .filter(|role| !role.is_empty())
                    .or_else(|| record.get("type").and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string();
                messages.push(SessionMessage {
                    role,
                    timestamp: record.get("timestamp").and_then(value_as_string),
                    text,
                });
            }
        }
        if !messages.is_empty() {
            records.push(SessionRecord {
                client: "claude-code".into(),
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

/// Ingest a Claude Code root, staging each session in adapter order,
/// each in its own transaction.
pub fn ingest_claude_code_root(
    conn: &mut Connection,
    unit_id: &str,
    root: &Path,
    now: &str,
) -> Result<SessionStageReport> {
    let mut total = SessionStageReport::default();
    for mut session in parse_claude_code_root(root)? {
        session
            .messages
            .retain(|message| matches!(message.role.as_str(), "user" | "assistant" | "human"));
        add_report(&mut total, stage_session(conn, unit_id, &session, now)?);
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
            "atlas-claude-code-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    /// Oracle: text blocks join with newlines, non-text blocks and
    /// malformed lines drop, the record type is the role fallback, and
    /// staging a replay is idempotent.
    #[test]
    fn claude_code_sessions_stage_text_blocks() {
        let dir = temp_dir("basic");
        let project = dir.join("projects/-work-app");
        fs::create_dir_all(&project).unwrap();
        fs::write(
            project.join("sess-1.jsonl"),
            concat!(
                "{\"type\":\"user\",\"timestamp\":\"2026-01-01T00:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"plain question\"}}\n",
                "{\"type\":\"assistant\",\"timestamp\":\"2026-01-01T00:01:00Z\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"part one\"},{\"type\":\"tool_use\",\"text\":\"ignored\"},{\"type\":\"text\",\"text\":\"part two\"}]}}\n",
                "not json\n",
                "{\"type\":\"system\",\"message\":{\"content\":\"\"}}\n"
            ),
        )
        .unwrap();

        let records = parse_claude_code_root(&dir).unwrap();
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.client, "claude-code");
        assert_eq!(record.session_id, "sess-1");
        assert_eq!(
            record.messages,
            vec![
                SessionMessage {
                    role: "user".into(),
                    timestamp: Some("2026-01-01T00:00:00Z".into()),
                    text: "plain question".into(),
                },
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: Some("2026-01-01T00:01:00Z".into()),
                    text: "part one\npart two".into(),
                }
            ]
        );

        let db_dir = temp_dir("db");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();
        let report = ingest_claude_code_root(&mut conn, "unit-1", &dir, "now").unwrap();
        assert_eq!(report.messages_staged, 2);
        let items = list_staged_items(&conn, Some("unit-1")).unwrap();
        assert_eq!(items.len(), 2);
        let replay = ingest_claude_code_root(&mut conn, "unit-1", &dir, "later").unwrap();
        assert_eq!(replay.messages_already_staged, 2);
    }

    #[test]
    fn missing_projects_directory_is_an_empty_input() {
        let dir = temp_dir("empty");
        assert!(parse_claude_code_root(&dir).unwrap().is_empty());
    }
}
