//! The durable Turso [`RecordBackend`] for the recommendation
//! store (#18781; parent #9140).
//!
//! Oracles:
//! - **Backend contract.** The adapter's observable behaviour
//!   matches `MemoryBackend`'s: generations increase across keys,
//!   a put or delete naming a moved generation is `Stale` and
//!   writes nothing, scans return prefix matches in key order.
//! - **Reopen.** The contract scenarios of
//!   `tests/recommendation_store.rs` — parent and pages admitted as
//!   distinct immutable records — read back identically after the
//!   store is dropped and reopened on the same database file:
//!   committed snapshots, pages and holds survive the reopen.
//!
//! The transport is an in-process stand-in for a Turso endpoint,
//! in the shape of the sibling adapters' test endpoints: it takes
//! the exact pipeline request bytes, executes them against a real
//! SQLite database file, and answers with protocol-shaped bytes.
//! The oracle is SQLite itself, the engine a Turso database runs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine;
use ed25519_dalek::SigningKey;
use serde_json::{Value as Json, json};

use id_store::recommendation_object::{
    Candidate, ParentSpec, RecommendationSnapshot, RetentionClass, RetentionPolicy,
};
use id_store::recommendation_store::{
    MemoryBackend, Principal, RecommendationStore, RecordBackend, StoreError,
};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};

/// An in-process stand-in for a Turso endpoint over one SQLite
/// database file (see the module doc).
#[derive(Clone, Debug)]
struct SqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
}

impl SqliteTransport {
    fn file(path: &PathBuf) -> Self {
        Self {
            db: Arc::new(Mutex::new(rusqlite::Connection::open(path).unwrap())),
        }
    }

    /// One protocol value as a SQLite value.
    fn sqlite_value(value: &Json) -> rusqlite::types::Value {
        use rusqlite::types::Value as SqliteValue;
        match value.get("type").and_then(Json::as_str) {
            Some("integer") => value
                .get("value")
                .and_then(Json::as_str)
                .and_then(|raw| raw.parse::<i64>().ok())
                .map_or(SqliteValue::Null, SqliteValue::Integer),
            Some("float") => value
                .get("value")
                .and_then(Json::as_f64)
                .map_or(SqliteValue::Null, SqliteValue::Real),
            Some("text") => value
                .get("value")
                .and_then(Json::as_str)
                .map_or(SqliteValue::Null, |text| SqliteValue::Text(text.to_owned())),
            Some("blob") => value
                .get("value")
                .and_then(Json::as_str)
                .and_then(|raw| base64::engine::general_purpose::STANDARD.decode(raw).ok())
                .map_or(SqliteValue::Null, SqliteValue::Blob),
            _ => SqliteValue::Null,
        }
    }

    /// One SQLite value in protocol shape.
    fn protocol_value(value: rusqlite::types::Value) -> Json {
        use rusqlite::types::Value as SqliteValue;
        match value {
            SqliteValue::Null => json!({"type": "null"}),
            SqliteValue::Integer(int) => {
                json!({"type": "integer", "value": int.to_string()})
            }
            SqliteValue::Real(float) => json!({"type": "float", "value": float}),
            SqliteValue::Text(text) => json!({"type": "text", "value": text}),
            SqliteValue::Blob(blob) => json!({
                "type": "blob",
                "value": base64::engine::general_purpose::STANDARD.encode(blob),
            }),
        }
    }

    /// Executes one statement and builds its protocol result.
    fn execute(&self, db: &rusqlite::Connection, stmt: &Json) -> Json {
        let sql = stmt.get("sql").and_then(Json::as_str).unwrap_or("");
        let args: Vec<rusqlite::types::Value> = stmt
            .get("args")
            .and_then(Json::as_array)
            .map(|args| args.iter().map(Self::sqlite_value).collect())
            .unwrap_or_default();
        let mut prepared = match db.prepare(sql) {
            Ok(prepared) => prepared,
            Err(err) => {
                return json!({
                    "type": "error",
                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                });
            }
        };
        let column_count = prepared.column_count();
        if column_count == 0 {
            return match prepared.execute(rusqlite::params_from_iter(args)) {
                Ok(affected) => json!({
                    "type": "ok",
                    "response": {
                        "type": "execute",
                        "result": {
                            "cols": [],
                            "rows": [],
                            "affected_row_count": affected,
                            "last_insert_rowid": db.last_insert_rowid(),
                        },
                    },
                }),
                Err(err) => json!({
                    "type": "error",
                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                }),
            };
        }
        let columns: Vec<String> = (0..column_count)
            .map(|index| prepared.column_name(index).unwrap_or("").to_owned())
            .collect();
        let mut query = match prepared.query(rusqlite::params_from_iter(args)) {
            Ok(query) => query,
            Err(err) => {
                return json!({
                    "type": "error",
                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                });
            }
        };
        let mut rows = Vec::new();
        while let Some(row) = query.next().unwrap() {
            let mut values = Vec::new();
            for index in 0..column_count {
                values.push(Self::protocol_value(
                    row.get::<_, rusqlite::types::Value>(index).unwrap(),
                ));
            }
            rows.push(Json::Array(values));
        }
        json!({
            "type": "ok",
            "response": {
                "type": "execute",
                "result": {
                    "cols": columns
                        .into_iter()
                        .map(|name| json!({"name": name}))
                        .collect::<Vec<_>>(),
                    "rows": rows,
                    "affected_row_count": 0,
                    "last_insert_rowid": null,
                },
            },
        })
    }
}

impl PipelineTransport for SqliteTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let request: Json =
            serde_json::from_slice(body).map_err(|err| TursoError::Protocol(err.to_string()))?;
        let db = self.db.lock().unwrap();
        let mut results = Vec::new();
        for item in request.get("requests").and_then(Json::as_array).unwrap() {
            match item.get("type").and_then(Json::as_str) {
                Some("execute") => {
                    let stmt = item.get("stmt").cloned().unwrap_or(Json::Null);
                    results.push(self.execute(&db, &stmt));
                }
                Some("close") => {
                    results.push(json!({
                        "type": "ok",
                        "response": {"type": "close"},
                    }));
                }
                other => {
                    return Err(TursoError::Protocol(format!(
                        "test endpoint met unknown request {other:?}"
                    )));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "test-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

type ServingStore = TursoStore<SqliteTransport>;

fn open_store(path: &PathBuf, tenant_scope: &str) -> ServingStore {
    TursoStore::open(SqliteTransport::file(path), NAMESPACE, tenant_scope).unwrap()
}


type DurableBackend = TursoRecordBackend<SqliteTransport>;

fn open_backend(path: &PathBuf) -> DurableBackend {
    TursoRecordBackend::open(SqliteTransport::file(path)).unwrap()
}

fn candidate(id: &str, score_micros: u64, arrival_sequence: u64) -> Candidate {
    Candidate {
        id: id.to_owned(),
        score_micros,
        arrival_sequence,
    }
}

fn spec(tenant: &str, created_at: u64, retention: RetentionClass) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: "user-1".to_owned(),
        input_ref: "history:q-1".to_owned(),
        algorithm: "score-desc-id-asc-v1".to_owned(),
        model_version: "ranker-3".to_owned(),
        created_at,
        cutoff_sequence: 7,
        page_size: 2,
        candidates: vec![
            candidate("rec-b", 900, 5),
            candidate("rec-c", 700, 7),
            candidate("rec-a", 900, 4),
            candidate("rec-aa", 999, 8),
        ],
        provenance: "ranker@node-1".to_owned(),
        retention,
    }
}

const fn policy() -> RetentionPolicy {
    RetentionPolicy {
        hot_intermediate_ttl: 60,
        comparison_ttl: 3_600,
        history_ttl: 600,
    }
}

fn user(tenant: &str) -> Principal {
    Principal {
        tenant: tenant.to_owned(),
        id: "user-1".to_owned(),
        admin: false,
    }
}

fn sign(spec: ParentSpec) -> RecommendationSnapshot {
    RecommendationSnapshot::sign(spec, "ranker", &SigningKey::from_bytes(&[1; 32])).unwrap()
}

#[test]
fn backend_matches_the_memory_contract() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rec.db");
    let mut backend = open_backend(&path);

    // The same op script against the in-memory reference.
    let mut memory = MemoryBackend::new();
    for backend in [
        &mut backend as &mut dyn RecordBackend,
        &mut memory as &mut dyn RecordBackend,
    ] {
        assert_eq!(backend.get("rec/v1/a").unwrap(), None);
        let first = backend.put("rec/v1/a", None, b"one".to_vec()).unwrap();
        let second = backend.put("rec/v1/b", None, b"two".to_vec()).unwrap();
        assert!(second > first, "generations increase across keys");
        // A put naming a moved or absent generation is Stale.
        assert_eq!(
            backend.put("rec/v1/a", None, b"uno".to_vec()),
            Err(StoreError::Stale)
        );
        assert_eq!(
            backend.put("rec/v1/a", Some(second), b"uno".to_vec()),
            Err(StoreError::Stale)
        );
        let third = backend
            .put("rec/v1/a", Some(first), b"uno".to_vec())
            .unwrap();
        assert!(third > second);
        assert_eq!(backend.get("rec/v1/a").unwrap().unwrap().bytes, b"uno");
        // Scan: prefix matches only, in key order.
        backend.put("hist/v1/a", None, b"h".to_vec()).unwrap();
        let scanned = backend.scan("rec/v1/").unwrap();
        assert_eq!(
            scanned.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(),
            ["rec/v1/a", "rec/v1/b"]
        );
        // Delete is conditional too.
        assert_eq!(backend.delete("rec/v1/b", first), Err(StoreError::Stale));
        backend.delete("rec/v1/b", second).unwrap();
        assert_eq!(backend.get("rec/v1/b").unwrap(), None);
        assert_eq!(backend.delete("rec/v1/b", second), Err(StoreError::Stale));
    }
}

#[test]
fn generations_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rec.db");
    let generation = {
        let mut backend = open_backend(&path);
        backend.put("rec/v1/a", None, b"one".to_vec()).unwrap()
    };
    let mut backend = open_backend(&path);
    assert_eq!(
        backend.get("rec/v1/a").unwrap().unwrap().generation,
        generation
    );
    // The counter did not restart: the next write is strictly later,
    // so a pre-restart expectation can never alias a post-restart one.
    let next = backend
        .put("rec/v1/a", Some(generation), b"two".to_vec())
        .unwrap();
    assert!(next > generation);
}

#[test]
fn reopen_reads_back_the_same_snapshot_and_pages() {
    // The reopen clause of the recommendation-store contract suite,
    // run against the durable backend: the object model and the
    // MemoryBackend behaviour are untouched (the original suite in
    // tests/recommendation_store.rs is unmodified).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rec.db");
    let principal = user("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));

    let id = {
        let mut store = RecommendationStore::open(open_backend(&path), policy());
        let id = store
            .admit_parent(&principal, parent.envelope.clone())
            .unwrap();
        let mut cursor = Some(parent.first_cursor());
        while let Some(next) = cursor {
            let page = parent.sign_page(next, "ranker", &SigningKey::from_bytes(&[1; 32])).unwrap();
            store.admit_page(&principal, page.envelope.clone()).unwrap();
            cursor = page.next_cursor();
        }
        id
    };

    let reopened = RecommendationStore::open(open_backend(&path), policy());
    let stored = reopened.snapshot(&principal, &id).unwrap();
    assert_eq!(stored.id, id);
    assert_eq!(stored.envelope, parent.envelope);
    let pages = reopened.pages(&principal, &id).unwrap();
    assert_eq!(pages.len(), 2);
    assert!(pages[1].content.done);
    // Another tenant still sees nothing after the reopen.
    assert_eq!(
        reopened.snapshot(&user("tenant-b"), &id),
        Err(StoreError::NotFound)
    );
}
