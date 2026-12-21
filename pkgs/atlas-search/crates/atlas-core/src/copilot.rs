//! GitHub Copilot (VS Code) conversation-export adapter (#14162).
//!
//! Mirrors `adapt_copilot` in the original `atlas-ingest.py` (there
//! labelled a template — format known, fully written): chat session
//! files live at `<root>/**/chatSessions/*.json` under workspaceStorage;
//! each request contributes its stripped question text as a user
//! message and its joined response values as an assistant message (the
//! assistant text itself is staged unstripped, exactly as the Python
//! adapter yields it). The session title is the file's `customTitle`;
//! messages carry no timestamps in this format.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::session_stage::{SessionMessage, SessionRecord, SessionStageReport, stage_session};

/// Read every Copilot chat session under `root`, in sorted path order
/// (the Python adapter's recursive glob order). Malformed files are
/// skipped, as in the Python adapter.
pub fn parse_copilot_root(root: &Path) -> Result<Vec<SessionRecord>> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    collect_chat_sessions(root, &mut files)?;
    files.sort_by_key(|path| path.to_string_lossy().into_owned());

    let mut records = Vec::new();
    for path in files {
        let bytes = fs::read(&path).map_err(|error| {
            Error::backend(format!(
                "copilot adapter: reading {}: {error}",
                path.display()
            ))
        })?;
        // The Python adapter skips a file it cannot parse.
        let Ok(data) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let mut messages = Vec::new();
        let requests = data.get("requests").and_then(Value::as_array);
        for request in requests.into_iter().flatten() {
            let question = request
                .get("message")
                .and_then(|message| message.get("text"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string();
            if !question.is_empty() {
                messages.push(SessionMessage {
                    role: "user".into(),
                    timestamp: None,
                    text: question,
                });
            }
            let answer = request
                .get("response")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
                .map(|item| {
                    item.get("value")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join("\n");
            if !answer.trim().is_empty() {
                messages.push(SessionMessage {
                    role: "assistant".into(),
                    timestamp: None,
                    text: answer,
                });
            }
        }
        if !messages.is_empty() {
            records.push(SessionRecord {
                client: "copilot".into(),
                session_id: path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                title: data
                    .get("customTitle")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                created_at: None,
                source_path: path.to_string_lossy().into_owned(),
                messages,
            });
        }
    }
    Ok(records)
}

/// Ingest a Copilot root, staging each session in adapter order, each
/// in its own transaction.
pub fn ingest_copilot_root(
    conn: &mut Connection,
    unit_id: &str,
    root: &Path,
    now: &str,
) -> Result<SessionStageReport> {
    let mut total = SessionStageReport::default();
    for mut session in parse_copilot_root(root)? {
        session
            .messages
            .retain(|message| matches!(message.role.as_str(), "user" | "assistant" | "human"));
        add_report(&mut total, stage_session(conn, unit_id, &session, now)?);
    }
    Ok(total)
}

fn collect_chat_sessions(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = fs::read_dir(dir).map_err(|error| {
        Error::backend(format!(
            "copilot adapter: listing {}: {error}",
            dir.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Error::backend(format!(
                "copilot adapter: reading entry in {}: {error}",
                dir.display()
            ))
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_chat_sessions(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "json")
            && path
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "chatSessions")
        {
            out.push(path);
        }
    }
    Ok(())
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
            "atlas-copilot-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    /// Oracle: each request yields its stripped question and its joined
    /// response independently — either may appear without the other;
    /// blank questions and blank responses drop; the title is the
    /// file's customTitle.
    #[test]
    fn copilot_chat_sessions_stage_requests() {
        let dir = temp_dir("basic");
        let sessions = dir.join("workspaceStorage/hash/chatSessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(
            sessions.join("chat-1.json"),
            serde_json::json!({
                "customTitle": "Debugging help",
                "requests": [
                    {"message": {"text": "  why does it fail?  "},
                     "response": [{"value": "Because of X."}, {"value": "Fix it with Y."}]},
                    {"message": {"text": "   "}, "response": [{"value": "orphan"}]},
                    {"message": {"text": "thanks"}, "response": [{"value": "  "}]}
                ]
            })
            .to_string(),
        )
        .unwrap();
        // A malformed sibling file is skipped, not fatal.
        fs::write(sessions.join("broken.json"), "{nope").unwrap();

        let records = parse_copilot_root(&dir).unwrap();
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.client, "copilot");
        assert_eq!(record.session_id, "chat-1");
        assert_eq!(record.title.as_deref(), Some("Debugging help"));
        assert_eq!(
            record.messages,
            vec![
                SessionMessage {
                    role: "user".into(),
                    timestamp: None,
                    text: "why does it fail?".into(),
                },
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: None,
                    text: "Because of X.\nFix it with Y.".into(),
                },
                // The question and response appends are independent in
                // the Python adapter: a blank question with a non-blank
                // response still yields the assistant message.
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: None,
                    text: "orphan".into(),
                },
                SessionMessage {
                    role: "user".into(),
                    timestamp: None,
                    text: "thanks".into(),
                }
            ]
        );

        let db_dir = temp_dir("db");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();
        let report = ingest_copilot_root(&mut conn, "unit-1", &dir, "now").unwrap();
        assert_eq!(report.messages_staged, 4);
        assert_eq!(list_staged_items(&conn, Some("unit-1")).unwrap().len(), 4);
        let replay = ingest_copilot_root(&mut conn, "unit-1", &dir, "later").unwrap();
        assert_eq!(replay.messages_already_staged, 4);
    }

    #[test]
    fn missing_root_is_an_empty_input() {
        let dir = temp_dir("empty");
        assert!(parse_copilot_root(&dir.join("nope")).unwrap().is_empty());
    }
}
