//! ABI.md drift audit (Run 269, 2027-01-02T10:29:24Z, base c00e21e2750b):
//! Pure Rust host-side integration test for `TursoRecordBackend` (#18781; parent
//! #9140) over an in-process SQLite stand-in. Verified zero FFI exports or Roc
//! platform ABI symbols and zero code-vs-spec drift (Refs #20792, Refs #20785).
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
use rusqlite::StatementStatus;
use serde_json::{Value as Json, json};

use id_store::recommendation_object::{
    Candidate, ParentSpec, RecommendationSnapshot, RetentionClass, RetentionPolicy,
};
use id_store::recommendation_store::{
    IdempotencyKey, MemoryBackend, Principal, RecommendationStore, RecordBackend, StoreError,
};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};

/// An in-process stand-in for a Turso endpoint over one SQLite
/// database file (see the module doc).
#[derive(Clone, Debug)]
struct SqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
    // Ceiling, calls, bytes, largest successful response, most rows.
    stats: Arc<Mutex<[usize; 5]>>,
    // (full scan steps, VM instructions) of the last completed query.
    query_cost: Arc<Mutex<(i32, i32)>>,
    // One boundary response can be lost, before or after SQL execution.
    boundary_fault: Arc<Mutex<Option<(&'static str, bool)>>>,
}

impl SqliteTransport {
    fn file(path: &PathBuf) -> Self {
        Self {
            db: Arc::new(Mutex::new(rusqlite::Connection::open(path).unwrap())),
            query_cost: Arc::default(),
            stats: Arc::new(Mutex::new([usize::MAX, 0, 0, 0, 0])),
            boundary_fault: Arc::new(Mutex::new(None)),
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
        drop(query);
        *self.query_cost.lock().unwrap() = (
            prepared.get_status(StatementStatus::FullscanStep),
            prepared.get_status(StatementStatus::VmStep),
        );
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
                    let mut fault = self.boundary_fault.lock().unwrap();
                    let inject = fault.as_ref().is_some_and(|(sql, _)| {
                        stmt.get("sql").and_then(Json::as_str) == Some(*sql)
                    });
                    if inject {
                        let (_, execute_first) = fault.take().unwrap();
                        if execute_first {
                            self.execute(&db, &stmt);
                        }
                        return Err(TursoError::Protocol("injected boundary failure".to_owned()));
                    }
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
        let rows = results
            .iter()
            .filter_map(|item| {
                item.pointer("/response/result/rows")?
                    .as_array()
                    .map(Vec::len)
            })
            .max()
            .unwrap_or_default();
        let bytes = serde_json::to_vec(&json!({"baton": "test-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))?;
        let mut stats = self.stats.lock().unwrap();
        if bytes.len() > stats[0] {
            return Err(TursoError::Protocol("fixture cap exceeded".to_owned()));
        }
        stats[1] += 1;
        stats[2] += bytes.len();
        stats[3] = stats[3].max(bytes.len());
        stats[4] = stats[4].max(rows);
        Ok(bytes)
    }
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
            scanned
                .iter()
                .map(|(key, _)| key.as_str())
                .collect::<Vec<_>>(),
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
fn literal_prefix_scans_match_memory_at_unicode_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let mut durable = open_backend(&dir.path().join("rec.db"));
    let mut memory = MemoryBackend::new();
    let keys = [
        "",
        "a",
        "a\0x",
        "a\0y",
        "a%_",
        "a%_suffix",
        "a'b",
        "a\u{d7ff}",
        "a\u{e000}",
        "a\u{10ffff}",
        "a\u{10ffff}suffix",
        "b",
        "café",
        "café/東京",
        "\u{10ffff}",
        "\u{10ffff}tail",
    ];
    for key in keys {
        let bytes = key.as_bytes().to_vec();
        memory.put(key, None, bytes.clone()).unwrap();
        durable.put(key, None, bytes).unwrap();
    }
    for prefix in keys.into_iter().chain(["a\0", "a%", "café/", "missing"]) {
        assert_eq!(
            durable.scan(prefix).unwrap(),
            memory.scan(prefix).unwrap(),
            "prefix {prefix:?}"
        );
    }
}

#[test]
fn selective_scan_skips_unrelated_records_on_both_sides() {
    let dir = tempfile::tempdir().unwrap();
    let transport = SqliteTransport::file(&dir.path().join("rec.db"));
    let mut backend = TursoRecordBackend::open(transport.clone()).unwrap();
    let prefix = "rec/v1/m/p/abc/";
    for suffix in ["01", "02"] {
        backend
            .put(&format!("{prefix}{suffix}"), None, vec![1])
            .unwrap();
    }
    let expected = backend.scan(prefix).unwrap();
    assert_eq!(expected.len(), 2);
    let (_, small_vm) = *transport.query_cost.lock().unwrap();

    // Bracket two matching pages with unrelated records. A lower bound
    // followed by client filtering would still visit the entire upper tail.
    let old_steps = {
        let db = transport.db.lock().unwrap();
        db.execute_batch(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<2048)
             INSERT INTO recommendation_records (key, generation, bytes)
             SELECT 'rec/v1/a/' || i, i+2, X'00' FROM n
             UNION ALL SELECT 'rec/v1/z/' || i, i+2050, X'00' FROM n;",
        )
        .unwrap();
        let mut old = db
            .prepare(
                "SELECT key, generation, bytes FROM recommendation_records
                 WHERE substr(key, 1, ?) = ? ORDER BY key",
            )
            .unwrap();
        let width = i64::try_from(prefix.chars().count()).unwrap();
        let mut rows = old.query(rusqlite::params![width, prefix]).unwrap();
        for (key, _) in &expected {
            let found: String = rows.next().unwrap().unwrap().get(0).unwrap();
            assert_eq!(&found, key);
        }
        assert!(rows.next().unwrap().is_none());
        drop(rows);
        old.get_status(StatementStatus::FullscanStep)
    };
    assert_eq!(backend.scan(prefix).unwrap(), expected);
    let (steps, large_vm) = *transport.query_cost.lock().unwrap();
    println!("recommendation prefix: old={old_steps} new={steps} VM={small_vm}/{large_vm}");
    assert!(old_steps >= 4096);
    assert_eq!(steps, 0);
    assert!(small_vm > 0 && large_vm <= small_vm * 2);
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
            let page = parent
                .sign_page(next, "ranker", &SigningKey::from_bytes(&[1; 32]))
                .unwrap();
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

#[test]
fn receipt_failures_roll_back_every_mutation_and_survive_reopen() {
    // Oracle: the complete pre-operation records (including generations) and
    // counter are unchanged on failure, both live and after reopening. Retry
    // commits once, and replay neither mutates records nor advances the counter.
    for scenario in ["place", "release", "compare", "uncompare", "delete"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rec.db");
        let transport = SqliteTransport::file(&path);
        let mut store = RecommendationStore::open(
            TursoRecordBackend::open(transport.clone()).unwrap(),
            policy(),
        );
        let mut principal = user("tenant-a");
        principal.admin = true;
        let before = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
        let after = sign(spec("tenant-a", 101, RetentionClass::HotIntermediate));
        let id = store
            .admit_parent(&principal, before.envelope.clone())
            .unwrap();
        let after_id = store
            .admit_parent(&principal, after.envelope.clone())
            .unwrap();
        let page = before
            .sign_page(
                before.first_cursor(),
                "ranker",
                &SigningKey::from_bytes(&[1; 32]),
            )
            .unwrap();
        store.admit_page(&principal, page.envelope).unwrap();
        if scenario == "release" || scenario == "delete" {
            store
                .set_legal_hold(
                    &principal,
                    &IdempotencyKey("setup".to_owned()),
                    &id,
                    scenario == "release",
                    None,
                )
                .unwrap();
        }
        let comparison = if scenario == "uncompare" {
            Some(
                store
                    .compare(
                        &principal,
                        &IdempotencyKey("setup".to_owned()),
                        &id,
                        &after_id,
                    )
                    .unwrap(),
            )
        } else {
            None
        };
        let old_hold = store.legal_hold(&principal, &id).unwrap();
        let key = IdempotencyKey(format!("failed-{scenario}"));
        let mutate =
            |store: &mut RecommendationStore<DurableBackend>| -> Result<String, StoreError> {
                match scenario {
                    "place" | "release" => store
                        .set_legal_hold(
                            &principal,
                            &key,
                            &id,
                            scenario == "place",
                            old_hold.generation,
                        )
                        .map(|result| result.to_string()),
                    "compare" => store
                        .compare(&principal, &key, &id, &after_id)
                        .map(|result| format!("{result:?}")),
                    "uncompare" => store
                        .release_comparison(&principal, &key, comparison.as_ref().unwrap())
                        .map(|result| result.to_string()),
                    "delete" => store
                        .delete(&principal, &key, &id)
                        .map(|result| result.to_string()),
                    _ => unreachable!(),
                }
            };
        let backend = store.into_backend();
        let original = backend.scan("").unwrap();
        let counter = |transport: &SqliteTransport| -> i64 {
            transport
                .db
                .lock()
                .unwrap()
                .query_row(
                    "SELECT value FROM recommendation_meta WHERE name = 'next_generation'",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };
        let original_counter = counter(&transport);
        let mut store = RecommendationStore::open(backend, policy());
        transport
            .db
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER reject_receipt BEFORE INSERT ON recommendation_records
             WHEN instr(NEW.key, '/i/') > 0
             BEGIN SELECT RAISE(ABORT, 'injected receipt failure'); END;",
            )
            .unwrap();
        assert_eq!(
            mutate(&mut store),
            Err(StoreError::Unavailable),
            "{scenario}"
        );
        assert_eq!(
            store.legal_hold(&principal, &id).unwrap(),
            old_hold,
            "{scenario}"
        );
        let backend = store.into_backend();
        assert_eq!(backend.scan("").unwrap(), original, "{scenario}");
        assert_eq!(counter(&transport), original_counter, "{scenario}");
        drop(backend);
        drop(transport);

        let transport = SqliteTransport::file(&path);
        let backend = TursoRecordBackend::open(transport.clone()).unwrap();
        assert_eq!(backend.scan("").unwrap(), original, "reopen {scenario}");
        assert_eq!(counter(&transport), original_counter, "reopen {scenario}");
        transport
            .db
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_receipt")
            .unwrap();
        let mut store = RecommendationStore::open(backend, policy());
        let result = mutate(&mut store).unwrap();
        let backend = store.into_backend();
        let committed = backend.scan("").unwrap();
        let receipt_suffix = format!("/i/{}", hex::encode(&key.0));
        assert!(
            committed
                .iter()
                .any(|(key, _)| key.ends_with(&receipt_suffix))
        );
        let committed_counter = counter(&transport);
        let mut store = RecommendationStore::open(backend, policy());
        assert_eq!(mutate(&mut store).unwrap(), result, "replay {scenario}");
        assert_eq!(
            store.into_backend().scan("").unwrap(),
            committed,
            "replay {scenario}"
        );
        assert_eq!(counter(&transport), committed_counter, "replay {scenario}");
    }
}

#[test]
fn transaction_rolls_back_prior_deletes_when_a_later_delete_fails() {
    // Oracle: a real SQLite trigger aborts the second delete; the first record
    // and its generation must be restored, not just the failing record.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rec.db");
    let transport = SqliteTransport::file(&path);
    let mut backend = TursoRecordBackend::open(transport.clone()).unwrap();
    let first = backend.put("a", None, vec![1]).unwrap();
    let second = backend.put("b", None, vec![2]).unwrap();
    let original = backend.scan("").unwrap();
    transport
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER reject_delete BEFORE DELETE ON recommendation_records
         WHEN OLD.key = 'b' BEGIN SELECT RAISE(ABORT, 'injected delete failure'); END;",
        )
        .unwrap();
    assert_eq!(
        backend.transaction(|backend| {
            backend.delete("a", first)?;
            backend.delete("b", second)
        }),
        Err(StoreError::Unavailable)
    );
    assert_eq!(backend.scan("").unwrap(), original);
    drop(backend);
    drop(transport);
    assert_eq!(open_backend(&path).scan("").unwrap(), original);
}

#[test]
fn ambiguous_boundaries_poison_the_backend_until_reopen() {
    // Oracle: no operation may reuse an ambiguously terminated session. A lost
    // COMMIT response can mean committed data; reopen observes SQLite's truth.
    for (boundary, execute_first) in [
        ("BEGIN", true),
        ("COMMIT", false),
        ("COMMIT", true),
        ("ROLLBACK", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rec.db");
        let transport = SqliteTransport::file(&path);
        let mut backend = TursoRecordBackend::open(transport.clone()).unwrap();
        *transport.boundary_fault.lock().unwrap() = Some((boundary, execute_first));
        let result = backend.transaction(|backend| {
            backend.put("a", None, vec![1])?;
            if boundary == "ROLLBACK" {
                Err(StoreError::Stale)
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err(StoreError::Unavailable));
        assert_eq!(backend.get("a"), Err(StoreError::Unavailable));
        assert_eq!(backend.scan(""), Err(StoreError::Unavailable));
        assert_eq!(
            backend.put("b", None, vec![2]),
            Err(StoreError::Unavailable)
        );
        assert_eq!(backend.delete("a", 1), Err(StoreError::Unavailable));
        drop(backend);
        drop(transport);
        let reopened = open_backend(&path);
        assert_eq!(
            reopened.get("a").unwrap().is_some(),
            boundary == "COMMIT" && execute_first
        );
    }
}

fn retention_fixture<B: RecordBackend>(store: &mut RecommendationStore<B>, size: usize) {
    for tenant in ["tenant-a", "tenant-b"] {
        let mut p = user(tenant);
        p.admin = true;
        let mut ids = Vec::new();
        for time in [100, 101, 102, 103] {
            let parent = sign(spec(tenant, time, RetentionClass::HotIntermediate));
            ids.push(store.admit_parent(&p, parent.envelope.clone()).unwrap());
            let page = parent
                .sign_page(
                    parent.first_cursor(),
                    "ranker",
                    &SigningKey::from_bytes(&[1; 32]),
                )
                .unwrap();
            store.admit_page(&p, page.envelope).unwrap();
        }
        store
            .compare(&p, &IdempotencyKey("compare".into()), &ids[0], &ids[1])
            .unwrap();
        store
            .set_legal_hold(&p, &IdempotencyKey("hold".into()), &ids[2], true, None)
            .unwrap();
        for i in 0..size {
            store
                .record_history(
                    &p,
                    &format!("q-{i:03}"),
                    &id_store::recommendation_object::HistoryRecord {
                        tenant: tenant.to_owned(),
                        input_ref: format!("q-{i}"),
                        created_at: if i % 3 == 0 { 100 } else { 9999 },
                    },
                )
                .unwrap();
        }
    }
}

#[test]
fn bounded_retention_matches_memory_across_pages_and_retries() {
    for size in [33, 129] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rec.db");
        let transport = SqliteTransport::file(&path);
        let mut actual = RecommendationStore::open(
            TursoRecordBackend::open(transport.clone()).unwrap(),
            policy(),
        );
        let mut expected = RecommendationStore::open(MemoryBackend::new(), policy());
        retention_fixture(&mut actual, size);
        retention_fixture(&mut expected, size);
        // Simulate a much larger page payload. Sweep needs only the parent and
        // the key range. The fixture never serves this modified body to a reader.
        transport.db.lock().unwrap().execute("UPDATE recommendation_records SET bytes=zeroblob(131072) WHERE key GLOB 'rec/v1/*/p/*'",[]).unwrap();
        *transport.stats.lock().unwrap() = [65536, 0, 0, 0, 0];
        assert_eq!(
            actual.backend().scan("rec/v1/"),
            Err(StoreError::Unavailable)
        );
        let oracle = expected.sweep(1000).unwrap();
        let result = actual.sweep(1000).unwrap();
        assert_eq!(result.snapshots, oracle.snapshots);
        assert_eq!(result.snapshots.len(), 2);
        assert_eq!(result.pages, 2);
        assert_eq!(result.history, oracle.history);
        let stats = *transport.stats.lock().unwrap();
        assert_eq!(stats[4], 32);
        println!(
            "sweep history_per_tenant={size} calls={} bytes={} largest={} max_rows={}",
            stats[1], stats[2], stats[3], stats[4]
        );
        *transport.stats.lock().unwrap() = [65536, 0, 0, 0, 0];
        let repeat = actual.sweep(1000).unwrap();
        assert!(repeat.snapshots.is_empty() && repeat.pages == 0 && repeat.history == 0);
        let stats = *transport.stats.lock().unwrap();
        println!(
            "repeat history_per_tenant={size} calls={} bytes={} largest={} max_rows={}",
            stats[1], stats[2], stats[3], stats[4]
        );
        *transport.stats.lock().unwrap() = [usize::MAX, 0, 0, 0, 0];
        let keys = actual
            .backend()
            .scan("")
            .unwrap()
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>();
        assert_eq!(keys, expected.backend().keys());
    }
}

#[test]
fn retention_reopens_after_a_lost_commit_and_reports_an_oversize_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rec.db");
    let transport = SqliteTransport::file(&path);
    let mut store = RecommendationStore::open(
        TursoRecordBackend::open(transport.clone()).unwrap(),
        policy(),
    );
    retention_fixture(&mut store, 40);
    *transport.boundary_fault.lock().unwrap() = Some(("COMMIT", true));
    assert!(matches!(store.sweep(1000), Err(StoreError::Unavailable)));
    drop(store);
    drop(transport);
    let t = SqliteTransport::file(&path);
    let mut reopened =
        RecommendationStore::open(TursoRecordBackend::open(t.clone()).unwrap(), policy());
    let rest = reopened.sweep(1000).unwrap();
    assert!(rest.snapshots.is_empty());
    assert_eq!(rest.history, 28);
    let mut history =
        RecommendationStore::open(TursoRecordBackend::open(t.clone()).unwrap(), policy());
    history
        .record_history(
            &user("third"),
            "big",
            &id_store::recommendation_object::HistoryRecord {
                tenant: "third".to_owned(),
                input_ref: "x".repeat(65536),
                created_at: 1,
            },
        )
        .unwrap();
    *t.stats.lock().unwrap() = [32768, 0, 0, 0, 0];
    assert!(matches!(history.sweep(1000), Err(StoreError::Unavailable)));
    *t.stats.lock().unwrap() = [usize::MAX, 0, 0, 0, 0];
    assert_eq!(history.sweep(1000).unwrap().history, 1);
}

#[test]
fn history_only_restarts_after_a_second_window_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rec.db");
    let t = SqliteTransport::file(&path);
    let mut store =
        RecommendationStore::open(TursoRecordBackend::open(t.clone()).unwrap(), policy());
    let p = user("history");
    for i in 0..70 {
        store
            .record_history(
                &p,
                &format!("{i:03}"),
                &id_store::recommendation_object::HistoryRecord {
                    tenant: p.tenant.clone(),
                    input_ref: format!("history {i}"),
                    created_at: 1,
                },
            )
            .unwrap();
    }
    let broken = store.backend().scan("hist/v1/").unwrap()[41].0.clone();
    t.db.lock().unwrap().execute_batch(&format!("CREATE TRIGGER pause BEFORE DELETE ON recommendation_records WHEN OLD.key='{broken}' BEGIN SELECT RAISE(ABORT,'pause'); END;")).unwrap();
    assert!(store.sweep(1000).is_err());
    assert_eq!(store.backend().scan("hist/v1/").unwrap().len(), 38);
    t.db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER pause")
        .unwrap();
    drop(store);
    let mut reopened = RecommendationStore::open(open_backend(&path), policy());
    assert_eq!(reopened.sweep(1000).unwrap().history, 38);
    assert!(reopened.backend().scan("hist/v1/").unwrap().is_empty());
}

#[test]
fn parent_stored_under_the_wrong_tenant_never_causes_a_delete() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rec.db");
    let mut store = RecommendationStore::open(open_backend(&path), policy());
    let snap = sign(spec("alpha", 1, RetentionClass::HotIntermediate));
    store
        .admit_parent(&user("alpha"), snap.envelope.clone())
        .unwrap();
    let (key, parent) = store.backend().scan("rec/v1/").unwrap().remove(0);
    let wrong = key.replace(&hex::encode("alpha"), &hex::encode("beta"));
    store.backend_mut().put(&wrong, None, parent.bytes).unwrap();
    let before = store.backend().scan("").unwrap();
    assert!(matches!(store.sweep(1000), Err(StoreError::Corrupt(_))));
    assert_eq!(store.backend().scan("").unwrap(), before);
}
