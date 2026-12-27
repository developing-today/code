//! Property-based audit suite for `id_store::recommendation_turso_store` (run 154948).
//!
//! Validates `TursoRecordBackend` against `MemoryBackend` as a model oracle across
//! compare-and-swap `put`/`delete`, prefix `scan`, transaction commit/rollback,
//! close/reopen durability, and poisoned-session fail-closed semantics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tempfile::tempdir;

#[derive(Clone, Debug)]
struct SqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
    boundary_fault: Arc<Mutex<Option<&'static str>>>,
}

impl SqliteTransport {
    fn open(path: &Path) -> Self {
        Self {
            db: Arc::new(Mutex::new(rusqlite::Connection::open(path).unwrap())),
            boundary_fault: Arc::new(Mutex::new(None)),
        }
    }

    fn fault_on(&self, sql: &'static str) {
        *self.boundary_fault.lock().unwrap() = Some(sql);
    }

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

    fn protocol_value(value: rusqlite::types::Value) -> Json {
        use rusqlite::types::Value as SqliteValue;
        match value {
            SqliteValue::Null => json!({"type": "null"}),
            SqliteValue::Integer(int) => json!({"type": "integer", "value": int.to_string()}),
            SqliteValue::Real(float) => json!({"type": "float", "value": float}),
            SqliteValue::Text(text) => json!({"type": "text", "value": text}),
            SqliteValue::Blob(blob) => json!({
                "type": "blob",
                "value": base64::engine::general_purpose::STANDARD.encode(blob),
            }),
        }
    }

    fn execute(&self, db: &rusqlite::Connection, stmt: &Json) -> Json {
        let sql = stmt.get("sql").and_then(Json::as_str).unwrap_or("");
        let args: Vec<rusqlite::types::Value> = stmt
            .get("args")
            .and_then(Json::as_array)
            .map(|items| items.iter().map(Self::sqlite_value).collect())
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
                    let mut fault = self.boundary_fault.lock().unwrap();
                    let inject = fault.is_some_and(|sql| {
                        stmt.get("sql").and_then(Json::as_str) == Some(sql)
                    });
                    if inject {
                        fault.take();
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
                        "unexpected pipeline request {other:?}"
                    )));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "test-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

fn key_for(prefix_idx: u8, suffix_idx: u8) -> String {
    let prefix = match prefix_idx % 3 {
        0 => "rec/v1/alpha/",
        1 => "rec/v1/beta/",
        _ => "rec/v1/gamma/",
    };
    format!("{prefix}k{suffix_idx}")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `TursoRecordBackend` matches `MemoryBackend` on CAS `put`, `delete`, `get`, and `scan`.
    #[test]
    fn turso_backend_matches_memory_backend_model_oracle(
        ops in prop::collection::vec(
            (0u8..4, 0u8..3, 0u8..6, prop::collection::vec(any::<u8>(), 0..32)),
            1..24,
        )
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec_oracle.sqlite");
        let mut turso = TursoRecordBackend::open(SqliteTransport::open(&db_path)).unwrap();
        let mut memory = MemoryBackend::default();

        for (kind, pfx, sfx, payload) in ops {
            let key = key_for(pfx, sfx);
            let current_gen = memory.get(&key).unwrap().map(|v| v.generation);
            match kind {
                0 => {
                    // Valid CAS put using current expected generation.
                    let t_res = turso.put(&key, current_gen, payload.clone());
                    let m_res = memory.put(&key, current_gen, payload);
                    prop_assert_eq!(t_res.ok(), m_res.ok());
                }
                1 => {
                    // Intentionally stale CAS put must fail with StoreError::Stale on both.
                    let wrong = Some(current_gen.unwrap_or(0).saturating_add(99));
                    let t_res = turso.put(&key, wrong, payload.clone());
                    let m_res = memory.put(&key, wrong, payload);
                    prop_assert!(matches!(t_res, Err(StoreError::Stale)));
                    prop_assert!(matches!(m_res, Err(StoreError::Stale)));
                }
                2 => {
                    // Delete with current generation (or stale 0 if absent).
                    let target_gen = current_gen.unwrap_or(0);
                    let t_res = turso.delete(&key, target_gen);
                    let m_res = memory.delete(&key, target_gen);
                    prop_assert_eq!(t_res.is_ok(), m_res.is_ok());
                    if t_res.is_err() {
                        prop_assert!(matches!(t_res, Err(StoreError::Stale)));
                    }
                }
                _ => {
                    let prefix = match pfx % 3 {
                        0 => "rec/v1/alpha/",
                        1 => "rec/v1/beta/",
                        _ => "rec/v1/",
                    };
                    let t_scan: Vec<(String, u64, Vec<u8>)> = turso
                        .scan(prefix)
                        .unwrap()
                        .into_iter()
                        .map(|(k, v)| (k, v.generation, v.bytes))
                        .collect();
                    let m_scan: Vec<(String, u64, Vec<u8>)> = memory
                        .scan(prefix)
                        .unwrap()
                        .into_iter()
                        .map(|(k, v)| (k, v.generation, v.bytes))
                        .collect();
                    prop_assert_eq!(t_scan, m_scan);
                }
            }
        }

        let t_all: Vec<(String, u64, Vec<u8>)> = turso
            .scan("rec/v1/")
            .unwrap()
            .into_iter()
            .map(|(k, v)| (k, v.generation, v.bytes))
            .collect();
        let m_all: Vec<(String, u64, Vec<u8>)> = memory
            .scan("rec/v1/")
            .unwrap()
            .into_iter()
            .map(|(k, v)| (k, v.generation, v.bytes))
            .collect();
        prop_assert_eq!(t_all, m_all);
    }

    /// Committed records survive close/reopen and preserve strictly increasing generations.
    #[test]
    fn turso_backend_persists_across_reopen_with_monotonic_generations(
        entries in prop::collection::vec(
            (0u8..8, prop::collection::vec(any::<u8>(), 0..48)),
            1..16,
        ),
        extra_payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec_reopen.sqlite");
        let mut expected: BTreeMap<String, (u64, Vec<u8>)> = BTreeMap::new();
        let mut max_gen = 0u64;

        {
            let mut backend = TursoRecordBackend::open(SqliteTransport::open(&db_path)).unwrap();
            for (idx, payload) in entries {
                let key = format!("rec/v1/persist/item-{idx}");
                let cur = expected.get(&key).map(|(g, _)| *g);
                let next_gen = backend.put(&key, cur, payload.clone()).unwrap();
                prop_assert!(next_gen > max_gen);
                max_gen = next_gen;
                expected.insert(key, (next_gen, payload));
            }
        }

        let mut reopened = TursoRecordBackend::open(SqliteTransport::open(&db_path)).unwrap();
        let scanned: BTreeMap<String, (u64, Vec<u8>)> = reopened
            .scan("rec/v1/persist/")
            .unwrap()
            .into_iter()
            .map(|(k, v)| (k, (v.generation, v.bytes)))
            .collect();
        prop_assert_eq!(scanned, expected);

        let after_reopen_gen = reopened
            .put("rec/v1/persist/post-reopen", None, extra_payload)
            .unwrap();
        prop_assert!(after_reopen_gen > max_gen);
    }

    /// Failed transactions roll back atomically and COMMIT faults poison the session.
    #[test]
    fn turso_backend_rollback_and_poisoned_session_fail_closed(
        seed_bytes in prop::collection::vec(any::<u8>(), 0..32),
        rolled_back_bytes in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec_tx.sqlite");
        let transport = SqliteTransport::open(&db_path);
        let mut backend = TursoRecordBackend::open(transport.clone()).unwrap();

        let g1 = backend.put("rec/v1/tx/base", None, seed_bytes.clone()).unwrap();

        let tx_err: Result<(), StoreError> = backend.transaction(|tx| {
            let _ = tx.put("rec/v1/tx/ephemeral", None, rolled_back_bytes.clone())?;
            Err(StoreError::Stale)
        });
        prop_assert!(matches!(tx_err, Err(StoreError::Stale)));
        prop_assert!(backend.get("rec/v1/tx/ephemeral").unwrap().is_none());
        let preserved = backend.get("rec/v1/tx/base").unwrap().unwrap();
        prop_assert_eq!(preserved.generation, g1);
        prop_assert_eq!(preserved.bytes, seed_bytes);

        // Inject a COMMIT boundary failure: session must transition to Poisoned.
        transport.fault_on("COMMIT");
        let poisoned = backend.put("rec/v1/tx/after-fault", None, vec![1, 2, 3]);
        prop_assert!(matches!(poisoned, Err(StoreError::Unavailable)));
        prop_assert!(matches!(
            backend.get("rec/v1/tx/base"),
            Err(StoreError::Unavailable)
        ));
        prop_assert!(matches!(
            backend.scan("rec/v1/tx/"),
            Err(StoreError::Unavailable)
        ));
    }
}
