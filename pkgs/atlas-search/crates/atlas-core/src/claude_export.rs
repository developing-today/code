//! Claude (Anthropic) data-export adapter (#14162).
//!
//! Mirrors `adapt_claude_export` in the original `atlas-ingest.py`: read
//! one `conversations.json` — a list of `{uuid, name, created_at,
//! chat_messages: [{sender, text, created_at}]}` — then hand each
//! conversation to the shared staging core.

use std::fs;
use std::path::Path;

use rusqlite::Connection;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::session_stage::{SessionMessage, SessionRecord, SessionStageReport, stage_session};

/// Build the staging record for one exported conversation. Messages with
/// missing or empty text are dropped, as in the Python adapter; a
/// conversation with no remaining messages (or no usable uuid) yields
/// `None`.
pub fn claude_export_record(conv: &Value, source_path: &str) -> Option<SessionRecord> {
    let mut messages = Vec::new();
    if let Some(chat_messages) = conv.get("chat_messages").and_then(Value::as_array) {
        for message in chat_messages {
            let Some(text) = message.get("text").and_then(Value::as_str) else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            messages.push(SessionMessage {
                role: message
                    .get("sender")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                timestamp: message.get("created_at").and_then(value_as_string),
                text: text.to_string(),
            });
        }
    }
    if messages.is_empty() {
        return None;
    }
    let session_id = conv
        .get("uuid")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())?;
    Some(SessionRecord {
        client: "claude".into(),
        session_id: session_id.to_string(),
        title: conv.get("name").and_then(Value::as_str).map(str::to_string),
        created_at: conv.get("created_at").and_then(value_as_string),
        source_path: source_path.to_string(),
        messages,
    })
}

/// Parse a `conversations.json` payload into staging records, in file
/// order. Invalid JSON or a non-array top level is an error, matching
/// Python's `json.load` failure; non-object entries are skipped (Python
/// would crash on them).
pub fn parse_claude_export(source_path: &str, bytes: &[u8]) -> Result<Vec<SessionRecord>> {
    let decoded = String::from_utf8_lossy(bytes);
    let value: Value = serde_json::from_str(&decoded).map_err(|error| {
        Error::backend(format!(
            "claude-export adapter: parsing {source_path}: {error}"
        ))
    })?;
    let Some(conversations) = value.as_array() else {
        return Err(Error::backend(format!(
            "claude-export adapter: {source_path} is not a JSON array of conversations"
        )));
    };
    Ok(conversations
        .iter()
        .filter(|conv| conv.is_object())
        .filter_map(|conv| claude_export_record(conv, source_path))
        .collect())
}

/// Ingest a Claude export: `root` is either the export folder (its
/// `conversations.json` is read) or the JSON file itself. A missing file
/// is an error, matching Python's `open` failure — unlike the folder-glob
/// adapters there is no empty-input case. Each conversation stages in its
/// own transaction, so an error may leave earlier ones committed.
pub fn ingest_claude_export_root(
    conn: &mut Connection,
    unit_id: &str,
    root: &Path,
    now: &str,
) -> Result<SessionStageReport> {
    let path = if root.is_dir() {
        root.join("conversations.json")
    } else {
        root.to_path_buf()
    };
    let bytes = fs::read(&path).map_err(|error| {
        Error::backend(format!(
            "claude-export adapter: reading {}: {error}",
            path.display()
        ))
    })?;
    let source_path = path.to_string_lossy().into_owned();
    let mut total = SessionStageReport::default();
    for mut session in parse_claude_export(&source_path, &bytes)? {
        // The Python ingest driver applies KEEP_ROLES before store_session
        // enumerates messages. Preserve that order for identical IDs.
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
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-claude-export-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    fn export_json() -> String {
        serde_json::json!([
            {
                "uuid": "c-1",
                "name": "First chat",
                "created_at": "2026-01-01T00:00:00Z",
                "chat_messages": [
                    {"sender": "human", "text": "hi", "created_at": "2026-01-01T00:01:00Z"},
                    {"sender": "assistant", "text": "hello", "created_at": "2026-01-01T00:02:00Z"},
                    {"sender": "assistant", "text": "", "created_at": "2026-01-01T00:03:00Z"},
                    {"sender": "assistant", "created_at": "2026-01-01T00:04:00Z"}
                ]
            },
            {
                "uuid": "c-2",
                "name": "Empty chat",
                "created_at": "2026-01-02T00:00:00Z",
                "chat_messages": []
            }
        ])
        .to_string()
    }

    /// Oracle: `adapt_claude_export` in atlas-ingest.py — only messages
    /// with text are kept, in order; conversations left with no messages
    /// are not yielded; uuid/name/created_at become the session identity.
    #[test]
    fn parses_python_claude_export_contract() {
        let records =
            parse_claude_export("conversations.json", export_json().as_bytes()).expect("records");
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.client, "claude");
        assert_eq!(record.session_id, "c-1");
        assert_eq!(record.title.as_deref(), Some("First chat"));
        assert_eq!(record.created_at.as_deref(), Some("2026-01-01T00:00:00Z"));
        assert_eq!(
            record.messages,
            vec![
                SessionMessage {
                    role: "human".into(),
                    timestamp: Some("2026-01-01T00:01:00Z".into()),
                    text: "hi".into(),
                },
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: Some("2026-01-01T00:02:00Z".into()),
                    text: "hello".into(),
                }
            ]
        );
    }

    /// Oracle: the Python driver resolves a folder root to its
    /// conversations.json, stages through the shared core, and replaying
    /// the same export stages nothing twice.
    #[test]
    fn ingests_folder_and_file_roots_with_replay_idempotence() {
        let dir = temp_dir("folder");
        fs::write(dir.join("conversations.json"), export_json()).unwrap();
        let db_dir = temp_dir("db");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();

        let report = ingest_claude_export_root(&mut conn, "unit-1", &dir, "ingested").unwrap();
        assert_eq!(report.messages_staged, 2);
        let items = list_staged_items(&conn, Some("unit-1")).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "hi");
        assert_eq!(items[1].text, "hello");
        let meta: Value = serde_json::from_str(items[0].meta.as_deref().unwrap()).unwrap();
        assert_eq!(meta["schema_version"], 1);
        assert_eq!(meta["fields"]["kind"], "prose");
        assert_eq!(meta["extras"]["client"], "claude");
        assert_eq!(meta["extras"]["session_id"], "c-1");
        let expected_source = dir
            .join("conversations.json")
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            meta["extras"]["session_source"].as_str(),
            Some(expected_source.as_str())
        );

        // The file itself is also a valid root, and replay is idempotent.
        let replay = ingest_claude_export_root(
            &mut conn,
            "unit-1",
            &dir.join("conversations.json"),
            "later",
        )
        .unwrap();
        assert_eq!(replay.messages_already_staged, 2);
        assert_eq!(replay.messages_staged, 0);
    }

    #[test]
    fn missing_file_and_malformed_payload_are_errors() {
        // Oracle: Python's open() raises for a missing export and
        // json.load raises for a malformed one — no empty-input case.
        let mut conn = Connection::open_in_memory().unwrap();
        let missing = temp_dir("missing").join("conversations.json");
        assert!(ingest_claude_export_root(&mut conn, "unit-1", &missing, "now").is_err());

        let dir = temp_dir("bad");
        fs::write(dir.join("conversations.json"), "{not json").unwrap();
        assert!(ingest_claude_export_root(&mut conn, "unit-1", &dir, "now").is_err());
    }
}
