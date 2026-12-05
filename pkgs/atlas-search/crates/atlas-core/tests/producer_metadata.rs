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
use atlas_core::repo_docs::{REPO_DOCS_UNIT, RepoRoot, ingest_repo_docs};
use atlas_core::reports;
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

fn item_meta(conn: &Connection, item_id: i64) -> String {
    conn.query_row("SELECT meta FROM items WHERE id = ?1", [item_id], |row| {
        row.get::<_, Option<String>>(0)
    })
    .expect("read item metadata")
    .expect("item metadata is present")
}

fn rewrite_to_legacy(conn: &Connection, item_id: i64) -> String {
    let envelope: Value = serde_json::from_str(&item_meta(conn, item_id)).expect("V1 metadata");
    let legacy = envelope["extras"].clone().to_string();
    conn.execute(
        "UPDATE items SET meta = ?1 WHERE id = ?2",
        rusqlite::params![legacy, item_id],
    )
    .expect("restore pre-envelope metadata bytes");
    legacy
}

fn chunk_snapshot(conn: &Connection, item_id: i64) -> Vec<(i64, String, String, String)> {
    let mut statement = conn
        .prepare(
            "SELECT idx, text, content_hash, created_at FROM chunks_raw \
             WHERE item_id = ?1 ORDER BY idx",
        )
        .expect("prepare chunk snapshot");
    statement
        .query_map([item_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .expect("query chunk snapshot")
        .collect::<std::result::Result<Vec<_>, _>>()
        .expect("collect chunk snapshot")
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
fn mutable_producers_restage_metadata_only_changes_and_preserve_legacy_noops() {
    // Repo docs: agent is source-owned metadata. An unchanged legacy
    // row must retain its bytes and chunk rows; a changed agent then
    // promotes that same row to V1 without changing its text.
    let repo_temp = TempDir::new("repo-metadata-change");
    let repo_root = repo_temp.0.join("code");
    std::fs::create_dir_all(&repo_root).expect("create repo metadata fixture");
    std::fs::write(
        repo_root.join("README.md"),
        "A stable repository document.\n",
    )
    .expect("write repo metadata fixture");
    let roots = [RepoRoot {
        repo: "developing-today/code".to_string(),
        root: repo_root.canonicalize().expect("canonical repo fixture"),
    }];
    let repo_conn = staging_db();
    let repo_items = ingest_repo_docs(&repo_conn, &roots, Some("muse"), Tier::Internal, NOW)
        .expect("stage repo metadata fixture");
    assert_eq!(repo_items.len(), 1);
    let repo_id = repo_items[0];
    let repo_legacy = rewrite_to_legacy(&repo_conn, repo_id);
    let repo_chunks = chunk_snapshot(&repo_conn, repo_id);
    assert!(
        ingest_repo_docs(&repo_conn, &roots, Some("muse"), Tier::Internal, "later")
            .expect("unchanged legacy repo row")
            .is_empty()
    );
    assert_eq!(item_meta(&repo_conn, repo_id), repo_legacy);
    assert_eq!(chunk_snapshot(&repo_conn, repo_id), repo_chunks);
    assert_eq!(
        ingest_repo_docs(&repo_conn, &roots, Some("worker"), Tier::Internal, "later")
            .expect("agent-only repo update"),
        vec![repo_id]
    );
    let repo_v1: Value = serde_json::from_str(&item_meta(&repo_conn, repo_id)).unwrap();
    assert_eq!(repo_v1["extras"]["agent"], "worker");
    assert_eq!(repo_v1["fields"]["sensitivity"], "personal");
    assert_eq!(
        ingest_repo_docs(&repo_conn, &roots, Some("worker"), Tier::Public, "later")
            .expect("sensitivity-only repo update"),
        vec![repo_id]
    );
    let repo_v1: Value = serde_json::from_str(&item_meta(&repo_conn, repo_id)).unwrap();
    assert_eq!(repo_v1["fields"]["sensitivity"], "shareable");
    assert_eq!(repo_v1["extras"]["sensitivity"], "public");

    // Notes: updated_at and sensitivity changes restage an unchanged
    // text row; a second V1-to-V1 sensitivity change also restages.
    let note_conn = staging_db();
    let mut note = NoteFile {
        rel_path: "metadata.md".to_string(),
        text: "A stable note.\n".to_string(),
        updated_at: Some(NOW.to_string()),
        sensitivity: Tier::Internal,
    };
    let note_id = notes::stage_note_file(&note_conn, notes::ZETTELKASTEN_UNIT, &note, NOW).unwrap();
    let note_legacy = rewrite_to_legacy(&note_conn, note_id);
    assert!(
        notes::stage_note_files(
            &note_conn,
            notes::ZETTELKASTEN_UNIT,
            &[note.clone()],
            "later"
        )
        .unwrap()
        .is_empty()
    );
    assert_eq!(item_meta(&note_conn, note_id), note_legacy);
    note.updated_at = Some("2026-12-05T00:00:00Z".to_string());
    note.sensitivity = Tier::Public;
    assert_eq!(
        notes::stage_note_files(
            &note_conn,
            notes::ZETTELKASTEN_UNIT,
            &[note.clone()],
            "later"
        )
        .unwrap(),
        vec![note_id]
    );
    let note_v1: Value = serde_json::from_str(&item_meta(&note_conn, note_id)).unwrap();
    assert_eq!(note_v1["fields"]["sensitivity"], "shareable");
    assert_eq!(note_v1["extras"]["updated_at"], "2026-12-05T00:00:00Z");
    note.sensitivity = Tier::Internal;
    assert_eq!(
        notes::stage_note_files(&note_conn, notes::ZETTELKASTEN_UNIT, &[note], "later").unwrap(),
        vec![note_id]
    );

    // Memory-lancedb entry: all source-owned metadata is compared
    // independently of content so an unchanged text is still updated.
    let memory_conn = staging_db();
    let mut entry = MemoryEntry {
        id: "metadata-entry".to_string(),
        text: "A stable memory entry.".to_string(),
        agent: Some("muse".to_string()),
        category: Some("fact".to_string()),
        importance: Some(0.6),
        created_at_ms: Some(1_764_000_000_000.0),
        sensitivity: Tier::Internal,
    };
    let first = memory::sync_memory_entries(
        &memory_conn,
        memory::AGENT_MEMORY_UNIT,
        std::slice::from_ref(&entry),
        NOW,
    )
    .unwrap();
    assert_eq!((first.added, first.restaged), (1, 0));
    let memory_id = list_staged_items(&memory_conn, Some(memory::AGENT_MEMORY_UNIT)).unwrap()[0].id;
    let _ = rewrite_to_legacy(&memory_conn, memory_id);
    entry.agent = Some("worker".to_string());
    entry.category = Some("decision".to_string());
    entry.importance = Some(0.9);
    entry.created_at_ms = Some(1_764_000_001_000.0);
    entry.sensitivity = Tier::Public;
    let changed = memory::sync_memory_entries(
        &memory_conn,
        memory::AGENT_MEMORY_UNIT,
        std::slice::from_ref(&entry),
        "later",
    )
    .unwrap();
    assert_eq!(
        (changed.added, changed.restaged, changed.unchanged),
        (0, 1, 0)
    );
    let memory_v1: Value = serde_json::from_str(&item_meta(&memory_conn, memory_id)).unwrap();
    assert_eq!(memory_v1["fields"]["sensitivity"], "shareable");
    assert_eq!(memory_v1["extras"]["agent"], "worker");
    assert_eq!(memory_v1["extras"]["category"], "decision");
    assert_eq!(memory_v1["extras"]["importance"], 0.9);
    entry.importance = Some(1.0);
    let changed_again = memory::sync_memory_entries(
        &memory_conn,
        memory::AGENT_MEMORY_UNIT,
        std::slice::from_ref(&entry),
        "later",
    )
    .unwrap();
    assert_eq!((changed_again.added, changed_again.restaged), (0, 1));
    let memory_v1: Value = serde_json::from_str(&item_meta(&memory_conn, memory_id)).unwrap();
    assert_eq!(memory_v1["extras"]["importance"], 1.0);

    // Fleet-memory file and research report are the other mutable
    // writer families. Both update provenance/sensitivity while text
    // stays fixed, including envelope-to-envelope updates.
    let memory_file_conn = staging_db();
    let mut memory_file = MemoryFile {
        rel_path: "MEMORY.md".to_string(),
        text: "A stable memory file.".to_string(),
        updated_at: Some(NOW.to_string()),
        sensitivity: Tier::Internal,
    };
    let memory_file_id = memory::stage_memory_file(
        &memory_file_conn,
        memory::FLEET_MEMORY_UNIT,
        &memory_file,
        NOW,
    )
    .unwrap();
    let memory_file_legacy = rewrite_to_legacy(&memory_file_conn, memory_file_id);
    assert_eq!(
        memory::stage_memory_file(
            &memory_file_conn,
            memory::FLEET_MEMORY_UNIT,
            &memory_file,
            "later"
        )
        .unwrap(),
        memory_file_id
    );
    assert_eq!(
        item_meta(&memory_file_conn, memory_file_id),
        memory_file_legacy
    );
    memory_file.updated_at = Some("2026-12-05T00:00:00Z".to_string());
    memory_file.sensitivity = Tier::Public;
    memory::stage_memory_file(
        &memory_file_conn,
        memory::FLEET_MEMORY_UNIT,
        &memory_file,
        "later",
    )
    .unwrap();
    let memory_file_v1: Value =
        serde_json::from_str(&item_meta(&memory_file_conn, memory_file_id)).unwrap();
    assert_eq!(memory_file_v1["fields"]["sensitivity"], "shareable");
    assert_eq!(
        memory_file_v1["extras"]["updated_at"],
        "2026-12-05T00:00:00Z"
    );
    memory_file.updated_at = Some("2026-12-05T00:01:00Z".to_string());
    memory_file.sensitivity = Tier::Internal;
    memory::stage_memory_file(
        &memory_file_conn,
        memory::FLEET_MEMORY_UNIT,
        &memory_file,
        "later",
    )
    .unwrap();
    let memory_file_v1: Value =
        serde_json::from_str(&item_meta(&memory_file_conn, memory_file_id)).unwrap();
    assert_eq!(memory_file_v1["fields"]["sensitivity"], "personal");
    assert_eq!(
        memory_file_v1["extras"]["updated_at"],
        "2026-12-05T00:01:00Z"
    );

    let report_conn = staging_db();
    let mut report = ResearchReport {
        rel_path: "reports/metadata.md".to_string(),
        text: "A stable research report.".to_string(),
        updated_at: Some(NOW.to_string()),
        sensitivity: Tier::Internal,
    };
    let report_id =
        reports::stage_research_report(&report_conn, reports::RESEARCH_REPORTS_UNIT, &report, NOW)
            .unwrap();
    let report_legacy = rewrite_to_legacy(&report_conn, report_id);
    assert_eq!(
        reports::stage_research_report(
            &report_conn,
            reports::RESEARCH_REPORTS_UNIT,
            &report,
            "later"
        )
        .unwrap(),
        report_id
    );
    assert_eq!(item_meta(&report_conn, report_id), report_legacy);
    report.updated_at = Some("2026-12-05T00:00:00Z".to_string());
    report.sensitivity = Tier::Public;
    reports::stage_research_report(
        &report_conn,
        reports::RESEARCH_REPORTS_UNIT,
        &report,
        "later",
    )
    .unwrap();
    let report_v1: Value = serde_json::from_str(&item_meta(&report_conn, report_id)).unwrap();
    assert_eq!(report_v1["fields"]["sensitivity"], "shareable");
    assert_eq!(report_v1["extras"]["updated_at"], "2026-12-05T00:00:00Z");
    report.updated_at = Some("2026-12-05T00:01:00Z".to_string());
    report.sensitivity = Tier::Internal;
    reports::stage_research_report(
        &report_conn,
        reports::RESEARCH_REPORTS_UNIT,
        &report,
        "later",
    )
    .unwrap();
    let report_v1: Value = serde_json::from_str(&item_meta(&report_conn, report_id)).unwrap();
    assert_eq!(report_v1["fields"]["sensitivity"], "personal");
    assert_eq!(report_v1["extras"]["updated_at"], "2026-12-05T00:01:00Z");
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
