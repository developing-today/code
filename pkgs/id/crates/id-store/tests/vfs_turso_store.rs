//! The VFS projector's serving-database store (#18489, second
//! slice; design H3 #14179 §1 and §3.1, H2 #14178 §3).
//!
//! Oracles:
//! - **Round trip.** The golden walk folded through the SQL store
//!   loads back a state equal to the one the in-memory reference
//!   store commits — rows, cursor, presentations, folded ids,
//!   unsealed records, outbox and sealed manifest — after the
//!   store is dropped and reopened on the same database.
//! - **Crash points.** Dropping and reopening the store between
//!   every commit converges to the same state as an unbroken run.
//! - **Single writer.** A commit whose expected cursor a rival
//!   already moved is a conflict and writes nothing.
//! - **Tables.** The H2/H3 tables hold what the design says:
//!   asserted entries as `vfs_locations` rows, a tombstone-only
//!   entry in `vfs_tombstone_only` with no row, signals in the
//!   outbox under their keys.
//! - **Scope isolation.** Two scopes share one database without
//!   touching each other's rows.
//!
//! The transport is an in-process stand-in for a Turso endpoint,
//! in the shape of the adapter's own test endpoint: it takes the
//! exact pipeline request bytes, executes them against a real
//! SQLite database file, and answers with protocol-shaped bytes.
//! The oracle is SQLite itself, the engine a Turso database runs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine;
use serde_json::{Value as Json, json};

use id_core::hash_profile::ProfileDispatch;

use id_store::location_index::TombstoneKind;
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{
    FoldRecord, MemoryStore, ScopeState, ScopeStore, StoreError, publish, run, seal_scope,
};
use id_store::vfs_turso_store::TursoStore;

use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, located, vectors};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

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

/// The H3 §7 records: S0, S1, S2, T0, T1, T2 (as in the first
/// slice's tests).
fn golden_records() -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let s0 = producer.snapshot(&vectors(&GENESIS));
    let mut names = GENESIS;
    names[1] = "r2-upload-renamed";
    let s1 = producer.snapshot(&vectors(&names));
    names[3] = "laptop-incoming-moved";
    let s2 = producer.snapshot(&vectors(&names));
    let t0 = producer.tombstone(
        TombstoneKind::Delete,
        &vfs_fixture::vector("laptop-incoming"),
    );
    let t1 = producer.tombstone(TombstoneKind::Delete, &vfs_fixture::vector("drive-shared"));
    let t2 = producer.tombstone(TombstoneKind::Stale, &vfs_fixture::vector("tar-member"));
    vec![s0, s1, s2, t0, t1, t2]
}

/// What the in-memory reference store commits for the same
/// records, sealed the same way.
fn expected_state(records: &[FoldRecord], chunk: usize, seal: bool) -> ScopeState {
    let mut bucket = BTreeMap::new();
    let layout = Layout::new(NAMESPACE, TENANT);
    for record in records {
        publish(&mut bucket, &layout, record).unwrap();
    }
    let mut store = MemoryStore::new();
    run(&mut store, NAMESPACE, TENANT, records, chunk, &dispatch()).unwrap();
    if seal {
        seal_scope(&mut store, &mut bucket, SIGNER, &key())
            .unwrap()
            .unwrap();
    }
    store.load().unwrap()
}

fn count(path: &PathBuf, sql: &str) -> i64 {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn golden_walk_round_trips_through_the_serving_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vfs.db");
    let records = golden_records();

    let mut store = open_store(&path, TENANT);
    let outcome = run(&mut store, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();
    assert_eq!(outcome.folded, 6);
    let mut bucket = BTreeMap::new();
    let layout = Layout::new(NAMESPACE, TENANT);
    for record in &records {
        publish(&mut bucket, &layout, record).unwrap();
    }
    seal_scope(&mut store, &mut bucket, SIGNER, &key())
        .unwrap()
        .unwrap();
    drop(store);

    // The tables hold the projection the design names.
    assert_eq!(
        count(
            &path,
            "SELECT count(*) FROM vfs_locations
              WHERE namespace = 'atlas' AND tenant_scope = 'tenant:atlas-home'"
        ),
        7
    );
    assert_eq!(count(&path, "SELECT count(*) FROM vfs_reference_outbox"), 9);
    assert_eq!(count(&path, "SELECT count(*) FROM vfs_folded_records"), 6);
    assert_eq!(count(&path, "SELECT count(*) FROM vfs_scope_cursor"), 1);
    assert_eq!(
        count(
            &path,
            "SELECT count(*) FROM sqlite_master
              WHERE type = 'index' AND name LIKE 'vfs_by_%'"
        ),
        4
    );

    let reopened = open_store(&path, TENANT);
    let loaded = reopened.load().unwrap();
    assert_eq!(loaded, expected_state(&records, 2, true));
    assert_eq!(loaded.rows().len(), 7);
    assert_eq!(loaded.outbox().len(), 9);
    assert!(loaded.unsealed().is_empty());
    assert!(loaded.previous().is_some());
}

#[test]
fn reopening_between_every_commit_converges() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vfs.db");
    let records = golden_records();
    for record in &records {
        let mut store = open_store(&path, TENANT);
        run(
            &mut store,
            NAMESPACE,
            TENANT,
            std::slice::from_ref(record),
            1,
            &dispatch(),
        )
        .unwrap();
        drop(store);
    }
    let reopened = open_store(&path, TENANT);
    assert_eq!(reopened.load().unwrap(), expected_state(&records, 1, false));
}

#[test]
fn a_rival_commit_conflicts_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vfs.db");
    let records = golden_records();

    let mut first = open_store(&path, TENANT);
    let mut second = open_store(&path, TENANT);
    let mut winner = ScopeState::new(NAMESPACE, TENANT).unwrap();
    winner.project(&records[..1], &dispatch());
    let mut loser = ScopeState::new(NAMESPACE, TENANT).unwrap();
    loser.project(&records[..2], &dispatch());

    first.commit(None, &winner).unwrap();
    assert_eq!(second.commit(None, &loser), Err(StoreError::Conflict));
    assert_eq!(second.load().unwrap(), winner);

    // The loser reloads, refolds on the winner's cursor and lands.
    let outcome = run(
        &mut second,
        NAMESPACE,
        TENANT,
        &records[1..2],
        1,
        &dispatch(),
    )
    .unwrap();
    assert_eq!(outcome.folded, 1);
    assert_eq!(second.load().unwrap(), loser);
}

#[test]
fn tombstone_only_entries_round_trip_without_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vfs.db");
    let mut producer = Producer::new();
    let s0 = producer.snapshot(&vectors(&GENESIS));
    // A tombstone for a location no snapshot ever asserted.
    let t9 = producer.tombstone(TombstoneKind::Delete, &located(9, 0, 0, false));
    let records = vec![s0, t9];

    let mut store = open_store(&path, TENANT);
    run(&mut store, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();
    let state = store.load().unwrap();
    let target = located(9, 0, 0, false);
    let entry = state
        .index()
        .entry(&target.content, &target.locator.parse().unwrap())
        .expect("the tombstone-only entry is in the index");
    assert!(entry.access_class.is_none());
    assert!(
        state
            .rows()
            .iter()
            .all(|row| row.content_id != target.content.to_string())
    );
    drop(store);

    assert_eq!(count(&path, "SELECT count(*) FROM vfs_tombstone_only"), 1);
    let reopened = open_store(&path, TENANT);
    assert_eq!(reopened.load().unwrap(), state);
}

#[test]
fn two_scopes_share_one_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vfs.db");
    let records = golden_records();
    const OTHER: &str = "tenant:other-home";

    let mut first = open_store(&path, TENANT);
    run(&mut first, NAMESPACE, TENANT, &records[..1], 1, &dispatch()).unwrap();
    // The fixture's records all belong to TENANT, so the second
    // scope exercises isolation with its own empty state: it
    // loads as uncommitted, commits, and reloads — while the
    // first scope's rows are untouched throughout.
    let mut second = open_store(&path, OTHER);
    assert!(second.load().is_none());
    let empty = ScopeState::new(NAMESPACE, OTHER).unwrap();
    second.commit(None, &empty).unwrap();
    assert_eq!(second.load().unwrap(), empty);

    assert_eq!(count(&path, "SELECT count(*) FROM vfs_scope_cursor"), 2);
    assert_eq!(
        count(
            &path,
            "SELECT count(*) FROM vfs_locations WHERE tenant_scope = 'tenant:other-home'"
        ),
        0
    );
    assert_eq!(
        first.load().unwrap(),
        expected_state(&records[..1], 1, false)
    );
}
