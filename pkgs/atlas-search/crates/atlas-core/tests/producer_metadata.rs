//! Producer adoption tests for Atlas Metadata V1 (C-META-05 / #19506).
//!
//! Oracles:
//! - `field-registry-v1.md` defines the typed V1 item-envelope fields.
//! - `metadata::project_metadata` is the reader compatibility oracle.
//! - The legacy producer bags remain in `extras` with their original JSON
//!   values, including nested classification records.

use std::path::{Path, PathBuf};

use atlas_core::boundary::ClassificationSegment;
use atlas_core::filters::Sensitivity;
use atlas_core::memory::{MemoryEntry, MemoryFile};
use atlas_core::metadata::{Compatibility, project_metadata};
use atlas_core::notes::{NoteFile, stage_note_file};
use atlas_core::repo_docs::{RepoRoot, ingest_repo_docs};
use atlas_core::reports::{RESEARCH_REPORTS_UNIT, ResearchReport, stage_research_report};
use atlas_core::session_stage::{SessionMessage, SessionRecord, stage_session};
use atlas_core::shards::Tier;
use atlas_core::stage::{
    ArtifactEntry, STAGE_V1_DDL, list_staged_items, stage_artifact, stage_classified_artifact,
    stage_sweep_item,
};
use atlas_core::{memory, notes};
use rusqlite::Connection;
use serde_json::Value;

const NOW: &str = "2026-12-04T00:00:00Z";

fn staging_db() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory staging database");
    conn.execute_batch(STAGE_V1_DDL).expect("staging schema v1");
    conn
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "atlas-producer-metadata-{}-{label}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).expect("create temp directory");
        Self(path.canonicalize().expect("canonical temp directory"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn assert_v1_item(
    item: &atlas_core::stage::StagedItem,
    producer: &str,
    kind: &str,
    extra_keys: &[&str],
) -> Value {
    let raw = item.meta.as_deref().expect("producer wrote metadata");
    let envelope: Value = serde_json::from_str(raw).expect("metadata JSON");
    assert_eq!(envelope["schema_version"], 1, "{}", item.unit_id);
    assert!(envelope["fields"].is_object(), "{}", item.unit_id);
    assert!(envelope["extras"].is_object(), "{}", item.unit_id);

    let projection = project_metadata(raw.as_bytes());
    assert_eq!(
        projection.status,
        Compatibility::Current,
        "{} must be readable as V1",
        item.unit_id
    );
    let fields = projection.fields.expect("current projection fields");
    assert_eq!(
        fields.get("source").and_then(Value::as_str),
        item.source.as_deref()
    );
    assert_eq!(fields.get("kind"), Some(&Value::from(kind)));
    assert_eq!(fields.get("sensitivity"), Some(&Value::from("personal")));
    assert!(
        fields["identity"]
            .as_str()
            .is_some_and(|value| value.starts_with("sha256:")),
        "{} has a stable item identity",
        item.unit_id
    );
    assert!(
        fields["content_hash"]
            .as_str()
            .is_some_and(|value| value.starts_with("sha256:")),
        "{} has a content hash",
        item.unit_id
    );
    assert_eq!(
        fields["chunking"]["chunk_count"].as_i64(),
        Some(item.chunk_count),
        "{} chunk count is derived from the rows",
        item.unit_id
    );
    assert!(fields["chunking"]["strategy"].is_string());
    assert_eq!(fields["provenance"]["producer"], producer);
    assert_eq!(fields["provenance"]["staged_at"], NOW);
    for key in extra_keys {
        assert!(
            projection.extras.contains_key(*key),
            "{} preserves legacy producer metadata key {key}",
            item.unit_id
        );
    }
    envelope
}

#[test]
fn unchanged_legacy_note_metadata_is_read_and_left_byte_exact() {
    let conn = staging_db();
    let file = NoteFile {
        rel_path: "legacy.md".to_string(),
        text: "A legacy note.\n".to_string(),
        updated_at: Some(NOW.to_string()),
        sensitivity: Tier::Internal,
    };
    let source = "note:legacy.md";
    let legacy_meta = serde_json::json!({
        "corpus": "zettelkasten",
        "agent": null,
        "source_ref": source,
        "updated_at": NOW,
        "sensitivity": "internal",
        "zone": "fleet",
        "rel_path": "legacy.md",
        "staged_at": NOW,
        "chunks": 1,
    })
    .to_string();
    conn.execute(
        "INSERT INTO items (unit_id, kind, source, text, sensitivity, created_at, meta) \
         VALUES (?1, 'note', ?2, ?3, 'internal', ?4, ?5)",
        rusqlite::params![
            notes::ZETTELKASTEN_UNIT,
            source,
            file.text,
            NOW,
            legacy_meta
        ],
    )
    .expect("insert pre-envelope row");

    let item_id = stage_note_file(&conn, notes::ZETTELKASTEN_UNIT, &file, "later")
        .expect("unchanged legacy note is accepted");
    let stored_meta: Option<String> = conn
        .query_row("SELECT meta FROM items WHERE id = ?1", [item_id], |row| {
            row.get(0)
        })
        .expect("read unchanged metadata");
    assert_eq!(stored_meta.as_deref(), Some(legacy_meta.as_str()));

    let projection = project_metadata(legacy_meta.as_bytes());
    assert_eq!(projection.status, Compatibility::LegacyUnversioned);
    assert_eq!(projection.extras["source_ref"], source);
    assert_eq!(projection.extras["updated_at"], NOW);
}

#[test]
fn all_producer_paths_write_v1_envelopes_and_preserve_legacy_extras() {
    let mut conn = staging_db();

    let artifact = ArtifactEntry {
        kind: "code".to_string(),
        repo: "developing-today/code".to_string(),
        path: "src/example.rs".to_string(),
        commit_sha: "0123456789abcdef0123456789abcdef01234567".to_string(),
        language: "rust".to_string(),
        sensitivity: Tier::Internal,
        text: "fn answer() -> u8 { 42 }\n".to_string(),
    };
    stage_artifact(&conn, "producer-artifact", &artifact, NOW).expect("stage artifact");

    stage_sweep_item(
        &conn,
        "producer-sweep",
        "session-logs",
        "session-log:example",
        "sha256:1111111111111111111111111111111111111111111111111111111111111111",
        "an exported session log",
        Tier::Internal,
        NOW,
    )
    .expect("stage sweep item");

    let classified = ArtifactEntry {
        kind: "config".to_string(),
        repo: "developing-today/code".to_string(),
        path: "nixos/example.nix".to_string(),
        commit_sha: "89abcdef0123456789abcdef0123456789abcdef".to_string(),
        language: "nix".to_string(),
        sensitivity: Tier::Internal,
        text: "{ services.example.enable = true; }\n".to_string(),
    };
    let segments = [ClassificationSegment::certain(
        0,
        classified.text.len(),
        Sensitivity::LocalOnly,
    )];
    stage_classified_artifact(&conn, "producer-classified", &classified, &segments, NOW)
        .expect("stage classified artifact");

    let session = SessionRecord {
        client: "opencode".to_string(),
        session_id: "session-1".to_string(),
        title: Some("metadata writer test".to_string()),
        created_at: Some(NOW.to_string()),
        source_path: "sessions/session-1.jsonl".to_string(),
        messages: vec![SessionMessage {
            role: "user".to_string(),
            timestamp: Some(NOW.to_string()),
            text: "hello from a session".to_string(),
        }],
    };
    stage_session(&mut conn, "producer-session", &session, NOW).expect("stage session");

    let repos = TempDir::new("repo-docs");
    let repo_root = repos.0.join("code");
    std::fs::create_dir_all(&repo_root).expect("create repo fixture");
    std::fs::write(repo_root.join("README.md"), "A repository document.\n")
        .expect("write repo fixture");
    let roots = [RepoRoot {
        repo: "developing-today/code".to_string(),
        root: repo_root.canonicalize().expect("canonical repo fixture"),
    }];
    ingest_repo_docs(&conn, &roots, Some("muse"), Tier::Internal, NOW).expect("stage repo docs");

    let note = NoteFile {
        rel_path: "sleep.md".to_string(),
        text: "A short note.\n".to_string(),
        updated_at: Some(NOW.to_string()),
        sensitivity: Tier::Internal,
    };
    stage_note_file(&conn, notes::ZETTELKASTEN_UNIT, &note, NOW).expect("stage note");

    let entry = MemoryEntry {
        id: "memory-1".to_string(),
        text: "A short memory.".to_string(),
        agent: Some("muse".to_string()),
        category: Some("fact".to_string()),
        importance: Some(0.8),
        created_at_ms: Some(1_764_000_000_000.0),
        sensitivity: Tier::Internal,
    };
    memory::stage_memory_entry(&conn, memory::AGENT_MEMORY_UNIT, &entry, NOW)
        .expect("stage memory");

    let memory_file = MemoryFile {
        rel_path: "MEMORY.md".to_string(),
        text: "A short fleet memory file.".to_string(),
        updated_at: Some(NOW.to_string()),
        sensitivity: Tier::Internal,
    };
    memory::stage_memory_file(&conn, "producer-memory-file", &memory_file, NOW)
        .expect("stage fleet memory file");

    let report = ResearchReport {
        rel_path: "designs/example.md".to_string(),
        text: "A short research report.".to_string(),
        updated_at: Some(NOW.to_string()),
        sensitivity: Tier::Internal,
    };
    stage_research_report(&conn, RESEARCH_REPORTS_UNIT, &report, NOW)
        .expect("stage research report");

    let items = list_staged_items(&conn, None).expect("list producer rows");
    assert_eq!(items.len(), 9, "one row from each producer writer path");
    let by_unit: std::collections::BTreeMap<_, _> = items
        .iter()
        .map(|item| (item.unit_id.as_str(), item))
        .collect();

    let artifact_item = by_unit["producer-artifact"];
    let artifact_meta = assert_v1_item(
        artifact_item,
        "stage_artifact",
        "code",
        &[
            "repo",
            "path",
            "commit_sha",
            "language",
            "unit",
            "embedded_at",
            "chunks",
        ],
    );
    assert_eq!(artifact_meta["extras"]["repo"], "developing-today/code");

    let sweep_meta = assert_v1_item(
        by_unit["producer-sweep"],
        "stage_sweep_item",
        "prose",
        &["source_class", "source_ref", "content_address", "chunks"],
    );
    assert_eq!(sweep_meta["extras"]["source_class"], "session-logs");

    let classified_meta = assert_v1_item(
        by_unit["producer-classified"],
        "stage_classified_artifact",
        "config",
        &[
            "repo",
            "path",
            "commit_sha",
            "language",
            "unit",
            "embedded_at",
            "chunks",
            "classification",
        ],
    );
    assert_eq!(
        classified_meta["extras"]["classification"][0]["schema_version"],
        1
    );

    assert_v1_item(
        by_unit["producer-session"],
        "session_stage",
        "prose",
        &[
            "client",
            "session_id",
            "session_title",
            "session_created_at",
            "session_source",
            "message_id",
            "sequence",
            "role",
            "message_timestamp",
            "content_hash",
            "chunks",
        ],
    );
    assert_v1_item(
        by_unit["repo-docs"],
        "repo_docs",
        "prose",
        &[
            "corpus",
            "agent",
            "source_ref",
            "updated_at",
            "sensitivity",
            "zone",
            "repo",
            "path",
            "language",
            "chunks",
        ],
    );
    assert_v1_item(
        by_unit[notes::ZETTELKASTEN_UNIT],
        "notes",
        "prose",
        &[
            "corpus",
            "agent",
            "source_ref",
            "updated_at",
            "sensitivity",
            "zone",
            "rel_path",
            "staged_at",
            "chunks",
        ],
    );
    assert_v1_item(
        by_unit[memory::AGENT_MEMORY_UNIT],
        "memory",
        "prose",
        &[
            "corpus",
            "agent",
            "source_ref",
            "updated_at",
            "sensitivity",
            "zone",
            "category",
            "importance",
            "lancedb_id",
            "staged_at",
            "chunks",
        ],
    );
    assert_v1_item(
        by_unit["producer-memory-file"],
        "memory_file",
        "prose",
        &[
            "corpus",
            "agent",
            "source_ref",
            "updated_at",
            "sensitivity",
            "zone",
            "rel_path",
            "staged_at",
            "chunks",
        ],
    );
    assert_v1_item(
        by_unit[RESEARCH_REPORTS_UNIT],
        "reports",
        "prose",
        &[
            "corpus",
            "agent",
            "source_ref",
            "updated_at",
            "sensitivity",
            "zone",
            "staged_at",
            "chunks",
        ],
    );
}
