//! Pass-4 property-based tests for `recommendation_turso_store` differential
//! equivalence with `MemoryBackend`, atomic transaction rollback, and file
//! reopen durability invariants (Refs #9140, #18781).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tempfile::tempdir;

#[derive(Clone, Debug)]
struct InProcessSqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
}

impl InProcessSqliteTransport {
    fn memory() -> Self {
        Self {
            db: Arc::new(Mutex::new(
                rusqlite::Connection::open_in_memory().expect("in-memory sqlite"),
            )),
        }
    }

    fn file(path: &Path) -> Self {
        Self {
            db: Arc::new(Mutex::new(
                rusqlite::Connection::open(path).expect("file sqlite"),
            )),
        }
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

    fn execute_stmt(db: &rusqlite::Connection, stmt: &Json) -> Json {
        let sql = stmt.get("sql").and_then(Json::as_str).unwrap_or("");
        let args: Vec<rusqlite::types::Value> = stmt
            .get("args")
            .and_then(Json::as_array)
            .map(|items| items.iter().map(Self::sqlite_value).collect())
            .unwrap_or_default();
        let mut prepared = match db.prepare(sql) {
            Ok(p) => p,
            Err(err) => {
                return json!({
                    "type": "error",
                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                });
            }
        };
        let col_count = prepared.column_count();
        if col_count == 0 {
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
        let cols: Vec<Json> = (0..col_count)
            .map(|idx| json!({"name": prepared.column_name(idx).unwrap_or("")}))
            .collect();
        let mut query = match prepared.query(rusqlite::params_from_iter(args)) {
            Ok(q) => q,
            Err(err) => {
                return json!({
                    "type": "error",
                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                });
            }
        };
        let mut rows = Vec::new();
        while let Some(row) = query.next().expect("sqlite row") {
            let mut vals = Vec::with_capacity(col_count);
            for idx in 0..col_count {
                vals.push(Self::protocol_value(
                    row.get::<_, rusqlite::types::Value>(idx).expect("col val"),
                ));
            }
            rows.push(Json::Array(vals));
        }
        json!({
            "type": "ok",
            "response": {
                "type": "execute",
                "result": {
                    "cols": cols,
                    "rows": rows,
                    "affected_row_count": 0,
                    "last_insert_rowid": null,
                },
            },
        })
    }
}

impl PipelineTransport for InProcessSqliteTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let req: Json =
            serde_json::from_slice(body).map_err(|err| TursoError::Protocol(err.to_string()))?;
        let db = self.db.lock().expect("sqlite lock");
        let mut results = Vec::new();
        for item in req
            .get("requests")
            .and_then(Json::as_array)
            .expect("requests array")
        {
            match item.get("type").and_then(Json::as_str) {
                Some("execute") => {
                    let stmt = item.get("stmt").cloned().unwrap_or(Json::Null);
                    results.push(Self::execute_stmt(&db, &stmt));
                }
                Some("close") => {
                    results.push(json!({"type": "ok", "response": {"type": "close"}}));
                }
                other => {
                    return Err(TursoError::Protocol(format!(
                        "unexpected request {other:?}"
                    )));
                }
            }
        }
        serde_json::to_vec(&json!({"results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

#[derive(Clone, Debug)]
enum BackendOp {
    PutIfAbsent {
        key: String,
        bytes: Vec<u8>,
    },
    PutCurrent {
        key: String,
        bytes: Vec<u8>,
    },
    PutWrongGen {
        key: String,
        wrong_gen: u64,
        bytes: Vec<u8>,
    },
    DeleteCurrent {
        key: String,
    },
    DeleteWrongGen {
        key: String,
        wrong_gen: u64,
    },
    Scan {
        prefix: String,
    },
}

fn key_strategy() -> BoxedStrategy<String> {
    prop_oneof![
        Just("snap/a".to_owned()),
        Just("snap/a/p1".to_owned()),
        Just("snap/ab".to_owned()),
        Just("hold/x".to_owned()),
        Just("hold/y".to_owned()),
        Just("receipt/r1".to_owned()),
    ]
    .boxed()
}

fn prefix_strategy() -> BoxedStrategy<String> {
    prop_oneof![
        Just(String::new()),
        Just("snap/".to_owned()),
        Just("snap/a".to_owned()),
        Just("hold/".to_owned()),
        Just("missing/".to_owned()),
    ]
    .boxed()
}

fn op_strategy() -> BoxedStrategy<BackendOp> {
    prop_oneof![
        (
            key_strategy(),
            proptest::collection::vec(any::<u8>(), 0..=16)
        )
            .prop_map(|(key, bytes)| BackendOp::PutIfAbsent { key, bytes }),
        (
            key_strategy(),
            proptest::collection::vec(any::<u8>(), 0..=16)
        )
            .prop_map(|(key, bytes)| BackendOp::PutCurrent { key, bytes }),
        (
            key_strategy(),
            1u64..=50u64,
            proptest::collection::vec(any::<u8>(), 0..=8)
        )
            .prop_map(|(key, wrong_gen, bytes)| BackendOp::PutWrongGen {
                key,
                wrong_gen,
                bytes,
            }),
        key_strategy().prop_map(|key| BackendOp::DeleteCurrent { key }),
        (key_strategy(), 1u64..=50u64)
            .prop_map(|(key, wrong_gen)| BackendOp::DeleteWrongGen { key, wrong_gen }),
        prefix_strategy().prop_map(|prefix| BackendOp::Scan { prefix }),
    ]
    .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `TursoRecordBackend` must match `MemoryBackend` on every conditional
    /// `put`, `delete`, `get`, and prefix `scan` outcome and key order.
    #[test]
    fn prop_turso_matches_memory_backend_differential_model(
        ops in proptest::collection::vec(op_strategy(), 1..=20),
    ) {
        let mut turso =
            TursoRecordBackend::open(InProcessSqliteTransport::memory()).expect("open turso");
        let mut mem = MemoryBackend::default();

        for op in ops {
            match op {
                BackendOp::PutIfAbsent { key, bytes } => {
                    let r_t = turso.put(&key, None, bytes.clone());
                    let r_m = mem.put(&key, None, bytes);
                    prop_assert_eq!(r_t.is_ok(), r_m.is_ok());
                    if let (Err(e_t), Err(e_m)) = (&r_t, &r_m) {
                        prop_assert_eq!(
                            matches!(e_t, StoreError::Stale),
                            matches!(e_m, StoreError::Stale)
                        );
                    }
                }
                BackendOp::PutCurrent { key, bytes } => {
                    let expected_t = turso.get(&key).expect("get t").map(|v| v.generation);
                    let expected_m = mem.get(&key).expect("get m").map(|v| v.generation);
                    prop_assert_eq!(expected_t.is_some(), expected_m.is_some());
                    let r_t = turso.put(&key, expected_t, bytes.clone());
                    let r_m = mem.put(&key, expected_m, bytes);
                    prop_assert!(r_t.is_ok() && r_m.is_ok());
                }
                BackendOp::PutWrongGen { key, wrong_gen, bytes } => {
                    let cur_t = turso.get(&key).expect("get t").map(|v| v.generation);
                    let cur_m = mem.get(&key).expect("get m").map(|v| v.generation);
                    let g_t = cur_t.map_or(wrong_gen, |g| g + wrong_gen);
                    let g_m = cur_m.map_or(wrong_gen, |g| g + wrong_gen);
                    prop_assert!(matches!(
                        turso.put(&key, Some(g_t), bytes.clone()),
                        Err(StoreError::Stale)
                    ));
                    prop_assert!(matches!(
                        mem.put(&key, Some(g_m), bytes),
                        Err(StoreError::Stale)
                    ));
                }
                BackendOp::DeleteCurrent { key } => {
                    let cur_t = turso.get(&key).expect("get t").map(|v| v.generation);
                    let cur_m = mem.get(&key).expect("get m").map(|v| v.generation);
                    if let (Some(g_t), Some(g_m)) = (cur_t, cur_m) {
                        prop_assert!(turso.delete(&key, g_t).is_ok());
                        prop_assert!(mem.delete(&key, g_m).is_ok());
                    }
                }
                BackendOp::DeleteWrongGen { key, wrong_gen } => {
                    let cur_t = turso.get(&key).expect("get t").map(|v| v.generation);
                    let cur_m = mem.get(&key).expect("get m").map(|v| v.generation);
                    let g_t = cur_t.map_or(wrong_gen, |g| g + wrong_gen);
                    let g_m = cur_m.map_or(wrong_gen, |g| g + wrong_gen);
                    prop_assert!(matches!(turso.delete(&key, g_t), Err(StoreError::Stale)));
                    prop_assert!(matches!(mem.delete(&key, g_m), Err(StoreError::Stale)));
                }
                BackendOp::Scan { prefix } => {
                    let s_t = turso.scan(&prefix).expect("scan t");
                    let s_m = mem.scan(&prefix).expect("scan m");
                    let pairs_t: Vec<(String, Vec<u8>)> =
                        s_t.into_iter().map(|(k, v)| (k, v.bytes)).collect();
                    let pairs_m: Vec<(String, Vec<u8>)> =
                        s_m.into_iter().map(|(k, v)| (k, v.bytes)).collect();
                    prop_assert_eq!(pairs_t, pairs_m);
                }
            }
        }
    }

    /// Aborting a `RecordBackend::transaction` must roll back all writes in
    /// that transaction, while committing persists all writes atomically.
    #[test]
    fn prop_transaction_commit_and_rollback_atomicity(
        v_initial in proptest::collection::vec(any::<u8>(), 1..=16),
        v_aborted in proptest::collection::vec(any::<u8>(), 1..=16),
        v_committed in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let mut turso =
            TursoRecordBackend::open(InProcessSqliteTransport::memory()).expect("open turso");
        let g0 = turso
            .put("snap/k1", None, v_initial.clone())
            .expect("seed put");

        // Transaction that writes two keys then returns Err(Stale) must roll back completely.
        let abort_res: Result<(), StoreError> = turso.transaction(|tx| {
            tx.put("snap/k1", Some(g0), v_aborted.clone())?;
            tx.put("snap/k2", None, v_aborted.clone())?;
            Err(StoreError::Stale)
        });
        prop_assert!(matches!(abort_res, Err(StoreError::Stale)));

        let after_abort_k1 = turso.get("snap/k1").expect("get k1").expect("k1 exists");
        prop_assert_eq!(after_abort_k1.bytes, v_initial);
        prop_assert_eq!(after_abort_k1.generation, g0);
        prop_assert!(turso.get("snap/k2").expect("get k2").is_none());

        // Committed transaction persists both writes atomically.
        let (g1, g2) = turso
            .transaction(|tx| {
                let g1 = tx.put("snap/k1", Some(g0), v_committed.clone())?;
                let g2 = tx.put("snap/k2", None, v_committed.clone())?;
                Ok((g1, g2))
            })
            .expect("commit tx");
        prop_assert!(g1 > g0 && g2 > g1);
        prop_assert_eq!(
            turso.get("snap/k1").expect("get k1").expect("k1").bytes,
            v_committed.clone()
        );
        prop_assert_eq!(
            turso.get("snap/k2").expect("get k2").expect("k2").bytes,
            v_committed
        );
    }

    /// Reopening `TursoRecordBackend` on the same SQLite file must preserve
    /// all records, exact bytes, and strictly monotonic generation allocation.
    #[test]
    fn prop_reopen_file_preserves_records_and_monotonic_generations(
        entries in proptest::collection::vec((key_strategy(), proptest::collection::vec(any::<u8>(), 0..=16)), 1..=8),
    ) {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("rec_pass4.sqlite");

        let mut max_gen = 0u64;
        let expected_scan = {
            let mut turso = TursoRecordBackend::open(InProcessSqliteTransport::file(&db_path))
                .expect("open file turso");
            for (k, bytes) in &entries {
                let cur = turso.get(k).expect("get").map(|v| v.generation);
                let g = turso.put(k, cur, bytes.clone()).expect("put");
                prop_assert!(g > max_gen);
                max_gen = g;
            }
            turso.scan("").expect("scan before drop")
        };

        let mut reopened = TursoRecordBackend::open(InProcessSqliteTransport::file(&db_path))
            .expect("reopen file turso");
        let after_scan = reopened.scan("").expect("scan after reopen");
        prop_assert_eq!(after_scan, expected_scan);

        let next_gen = reopened
            .put("post/reopen", None, b"after".to_vec())
            .expect("put after reopen");
        prop_assert!(next_gen > max_gen);
    }
}
