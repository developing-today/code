//! ChatGPT conversation-export adapter (#14162).
//!
//! Mirrors `adapt_chatgpt` and `_chatgpt_walk` in the original
//! `atlas-ingest.py`: read `conversations*.json` shards from an export
//! folder or a `.zip` archive, walk each conversation's mapping tree from
//! its root to `current_node`, then hand each session to the shared
//! staging core.

use std::collections::HashSet;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::session_stage::{SessionMessage, SessionRecord, SessionStageReport, stage_session};

/// Walk one conversation's mapping tree, root first, following `parent`
/// links back from `current_node`. Only the chain to `current_node` is
/// staged; side branches are excluded, as in `_chatgpt_walk`. A parent
/// cycle would loop the Python adapter forever, so the walk stops at the
/// first repeated node instead — the one deliberate deviation, noted here.
pub fn walk_chatgpt_conversation(conv: &Value) -> Vec<SessionMessage> {
    let Some(mapping) = conv.get("mapping").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut chain: Vec<&Value> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut current = conv.get("current_node").and_then(Value::as_str);
    while let Some(node_id) = current {
        if !seen.insert(node_id) {
            break;
        }
        let Some(node) = mapping.get(node_id) else {
            break;
        };
        chain.push(node);
        current = node.get("parent").and_then(Value::as_str);
    }

    let mut messages = Vec::new();
    for node in chain.iter().rev() {
        let Some(message) = node.get("message").and_then(Value::as_object) else {
            continue;
        };
        let parts = message
            .get("content")
            .and_then(|content| content.get("parts"))
            .and_then(Value::as_array);
        let text = parts
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        if text.trim().is_empty() {
            continue;
        }
        messages.push(SessionMessage {
            role: message
                .get("author")
                .and_then(|author| author.get("role"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            timestamp: message.get("create_time").and_then(value_as_string),
            text,
        });
    }
    messages
}

/// Build the staging record for one conversation in a shard. Returns
/// `None` for conversations with no stageable messages or no usable ID
/// (Python yields a `None` ID downstream; a stable identity cannot be
/// formed for those, so they are skipped and noted here).
pub fn chatgpt_record(conv: &Value, source_path: &str) -> Option<SessionRecord> {
    let messages = walk_chatgpt_conversation(conv);
    if messages.is_empty() {
        return None;
    }
    let session_id = ["conversation_id", "id"]
        .iter()
        .filter_map(|key| conv.get(*key).and_then(Value::as_str))
        .find(|id| !id.is_empty())?;
    Some(SessionRecord {
        client: "chatgpt".into(),
        session_id: session_id.to_string(),
        title: conv
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string),
        created_at: conv.get("create_time").and_then(value_as_string),
        source_path: source_path.to_string(),
        messages,
    })
}

/// Parse one shard's bytes (a JSON array of conversations) into staging
/// records, in shard order. A shard that is not valid JSON or not an
/// array is an error, matching Python's `json.load` failure; non-object
/// entries are skipped (Python would crash on them).
pub fn parse_chatgpt_shard(source_path: &str, bytes: &[u8]) -> Result<Vec<SessionRecord>> {
    let decoded = String::from_utf8_lossy(bytes);
    let value: Value = serde_json::from_str(&decoded).map_err(|error| {
        Error::backend(format!("chatgpt adapter: parsing {source_path}: {error}"))
    })?;
    let Some(conversations) = value.as_array() else {
        return Err(Error::backend(format!(
            "chatgpt adapter: {source_path} is not a JSON array of conversations"
        )));
    };
    Ok(conversations
        .iter()
        .filter(|conv| conv.is_object())
        .filter_map(|conv| chatgpt_record(conv, source_path))
        .collect())
}

/// Ingest a ChatGPT export root: a `.zip` file or a folder of
/// `conversations*.json` shards. A nonexistent folder is an empty input,
/// matching Python's glob behavior; a missing or unreadable `.zip` is an
/// error, matching `zipfile.ZipFile`. Each session stages in its own
/// transaction, so an error may leave earlier sessions committed.
pub fn ingest_chatgpt_root(
    conn: &mut Connection,
    unit_id: &str,
    root: &Path,
    now: &str,
) -> Result<SessionStageReport> {
    let mut total = SessionStageReport::default();
    for (source_path, bytes) in read_chatgpt_shards(root)? {
        for mut session in parse_chatgpt_shard(&source_path, &bytes)? {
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

/// Collect `(source_path, bytes)` for every shard in the export, in the
/// order Python reads them: archive order for a `.zip`, sorted path order
/// for a folder. Zip member source paths are `"<root>!<member>"`, exactly
/// the Python adapter's source label.
fn read_chatgpt_shards(root: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    if root.extension().is_some_and(|extension| extension == "zip") {
        let bytes = fs::read(root).map_err(|error| {
            Error::backend(format!(
                "chatgpt adapter: reading {}: {error}",
                root.display()
            ))
        })?;
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|error| {
            Error::backend(format!(
                "chatgpt adapter: opening {}: {error}",
                root.display()
            ))
        })?;
        let mut shards = Vec::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|error| {
                Error::backend(format!(
                    "chatgpt adapter: reading entry {index} in {}: {error}",
                    root.display()
                ))
            })?;
            let name = entry
                .name()
                .map_err(|error| {
                    Error::backend(format!(
                        "chatgpt adapter: reading entry {index} name in {}: {error}",
                        root.display()
                    ))
                })?
                .into_owned();
            let base = name.rsplit('/').next().unwrap_or(&name);
            if !(base.starts_with("conversations") && base.ends_with(".json")) {
                continue;
            }
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|error| {
                Error::backend(format!(
                    "chatgpt adapter: reading {name} in {}: {error}",
                    root.display()
                ))
            })?;
            shards.push((format!("{}!{name}", root.display()), data));
        }
        return Ok(shards);
    }

    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(Error::backend(format!(
                "chatgpt adapter: listing {}: {error}",
                root.display()
            )));
        }
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            Error::backend(format!(
                "chatgpt adapter: reading entry in {}: {error}",
                root.display()
            ))
        })?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("conversations") && name.ends_with(".json") && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    let mut shards = Vec::new();
    for path in files {
        let bytes = fs::read(&path).map_err(|error| {
            Error::backend(format!(
                "chatgpt adapter: reading {}: {error}",
                path.display()
            ))
        })?;
        shards.push((path.to_string_lossy().into_owned(), bytes));
    }
    Ok(shards)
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
    use proptest::prelude::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-chatgpt-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temporary directory");
        dir
    }

    fn conversation(chain_text: &str) -> Value {
        serde_json::json!({
            "conversation_id": "conv-1",
            "title": "Greeting",
            "create_time": 1700000000.5,
            "current_node": "n2",
            "mapping": {
                "n0": {"parent": null, "message": null},
                "n1": {"parent": "n0", "message": {
                    "author": {"role": "user"},
                    "create_time": 1700000001.0,
                    "content": {"parts": [chain_text]}
                }},
                "n2": {"parent": "n1", "message": {
                    "author": {"role": "assistant"},
                    "create_time": 1700000002.0,
                    "content": {"parts": ["answer", {"asset_pointer": "file-1"}, "tail"]}
                }},
                "side": {"parent": "n1", "message": {
                    "author": {"role": "assistant"},
                    "create_time": 1700000003.0,
                    "content": {"parts": ["side branch — not on the current chain"]}
                }}
            }
        })
    }

    /// Oracle: `_chatgpt_walk` in atlas-ingest.py — only the chain from the
    /// root to `current_node` is walked, in root→leaf order; non-string
    /// parts contribute nothing; the joined text keeps string parts in
    /// order separated by newlines.
    #[test]
    fn walk_follows_only_the_current_node_chain_root_to_leaf() {
        let messages = walk_chatgpt_conversation(&conversation("hello"));
        assert_eq!(
            messages,
            vec![
                SessionMessage {
                    role: "user".into(),
                    timestamp: Some("1700000001.0".into()),
                    text: "hello".into(),
                },
                SessionMessage {
                    role: "assistant".into(),
                    timestamp: Some("1700000002.0".into()),
                    text: "answer\ntail".into(),
                }
            ]
        );
        let record = chatgpt_record(&conversation("hello"), "shard.json").expect("record");
        assert_eq!(record.client, "chatgpt");
        assert_eq!(record.session_id, "conv-1");
        assert_eq!(record.title.as_deref(), Some("Greeting"));
        assert_eq!(record.created_at.as_deref(), Some("1700000000.5"));
    }

    /// Oracle: the Python folder driver reads sorted `conversations*.json`
    /// shards only, applies KEEP_ROLES before enumeration, and replaying
    /// the same export stages nothing twice.
    #[test]
    fn ingests_sorted_folder_shards_with_python_identity() {
        let dir = temp_dir("folder");
        let mut system_conv = conversation("ignored system text");
        system_conv["conversation_id"] = Value::String("conv-sys".into());
        system_conv["mapping"]["n1"]["message"]["author"]["role"] = Value::String("system".into());
        system_conv["mapping"]["n2"]["message"]["author"]["role"] = Value::String("system".into());
        fs::write(
            dir.join("conversations-2.json"),
            serde_json::to_string(&vec![system_conv]).unwrap(),
        )
        .unwrap();
        fs::write(
            dir.join("conversations-1.json"),
            serde_json::to_string(&vec![conversation("first shard")]).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("other.json"), "[]").unwrap();
        fs::write(dir.join("conversations-notes.txt"), "not a shard").unwrap();

        let db_dir = temp_dir("db");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();
        let report = ingest_chatgpt_root(&mut conn, "unit-1", &dir, "ingested").unwrap();
        assert_eq!(report.messages_staged, 2);
        assert_eq!(report.messages_skipped, 0);
        let items = list_staged_items(&conn, Some("unit-1")).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "first shard");
        assert_eq!(items[1].text, "answer\ntail");
        let meta: Value = serde_json::from_str(items[0].meta.as_deref().unwrap()).unwrap();
        assert_eq!(meta["schema_version"], 1);
        assert_eq!(meta["extras"]["client"], "chatgpt");
        assert_eq!(meta["extras"]["session_id"], "conv-1");
        assert_eq!(meta["extras"]["sequence"], 0);
        let expected_source = dir
            .join("conversations-1.json")
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            meta["extras"]["session_source"].as_str(),
            Some(expected_source.as_str())
        );

        let replay = ingest_chatgpt_root(&mut conn, "unit-1", &dir, "later").unwrap();
        assert_eq!(replay.messages_already_staged, 2);
        assert_eq!(replay.messages_staged, 0);
    }

    /// Oracle: the Python zip driver matches members by basename and
    /// labels each session's source `"<root>!<member>"`.
    #[test]
    fn ingests_zip_export_with_member_source_paths() {
        let dir = temp_dir("zip");
        let zip_path = dir.join("export.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("conversations.json", options).unwrap();
            std::io::Write::write_all(
                &mut writer,
                serde_json::to_string(&vec![conversation("zipped")])
                    .unwrap()
                    .as_bytes(),
            )
            .unwrap();
            writer
                .start_file("nested/conversations-9.json", options)
                .unwrap();
            std::io::Write::write_all(&mut writer, b"[]").unwrap();
            writer.start_file("user.json", options).unwrap();
            std::io::Write::write_all(&mut writer, b"{}").unwrap();
            writer.finish().unwrap();
        }

        let db_dir = temp_dir("zipdb");
        let db = db_dir.join("stage.db");
        provision_staging_db(&db).unwrap();
        let mut conn = Connection::open(&db).unwrap();
        let report = ingest_chatgpt_root(&mut conn, "unit-1", &zip_path, "ingested").unwrap();
        assert_eq!(report.messages_staged, 2);
        let items = list_staged_items(&conn, Some("unit-1")).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "zipped");
        let meta: Value = serde_json::from_str(items[0].meta.as_deref().unwrap()).unwrap();
        assert_eq!(
            meta["extras"]["session_source"],
            format!("{}!conversations.json", zip_path.display())
        );
    }

    #[test]
    fn missing_folder_is_empty_and_malformed_shard_is_an_error() {
        // Oracle: Python's glob yields nothing for a missing folder, while
        // json.load raises on a malformed shard.
        let missing = temp_dir("missing").join("no-root");
        let mut conn = Connection::open_in_memory().unwrap();
        let report = ingest_chatgpt_root(&mut conn, "unit-1", &missing, "now").unwrap();
        assert_eq!(report, SessionStageReport::default());

        let dir = temp_dir("bad");
        fs::write(dir.join("conversations-1.json"), "{not json").unwrap();
        assert!(ingest_chatgpt_root(&mut conn, "unit-1", &dir, "now").is_err());
    }

    proptest! {
        /// Oracle: Python's parts model — string parts only, joined with
        /// "\n" in order (empty strings included); a message whose joined
        /// text is blank is not yielded.
        #[test]
        fn parts_match_python_join_model(parts in prop::collection::vec(prop::option::of("[a-z\\n ]{0,20}"), 0..12)) {
            // Python joins only the string parts; non-strings leave no
            // separator behind.
            let expected = parts.iter().filter_map(|part| part.as_deref()).collect::<Vec<_>>().join("\n");
            let json_parts: Vec<Value> = parts.iter().map(|part| match part {
                Some(text) => Value::String(text.clone()),
                None => serde_json::json!({"asset_pointer": "file-x"}),
            }).collect();
            let conv = serde_json::json!({
                "current_node": "n1",
                "mapping": {
                    "n1": {"parent": null, "message": {
                        "author": {"role": "user"},
                        "content": {"parts": json_parts}
                    }}
                }
            });
            let messages = walk_chatgpt_conversation(&conv);
            if expected.trim().is_empty() {
                prop_assert!(messages.is_empty());
            } else {
                prop_assert_eq!(messages.len(), 1);
                prop_assert_eq!(&messages[0].text, &expected);
            }
        }
    }
}
