//! Property-based model-equivalence and persistence tests for
//! `TursoRecordBackend` (Refs #18781, #9140, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tempfile::tempdir;

use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};

#[derive(Clone, Debug)]
struct SqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
}

impl SqliteTransport {
    fn open(path: &Path) -> Self {
        Self {
            db: Arc::new(Mutex::new(rusqlite::Connection::open(path).unwrap())),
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
                        "unexpected request kind {other:?}"
                    )));
                }
            }
        }
        Ok(serde_json::to_vec(&json!({
            "baton": null,
            "base_url": null,
            "results": results,
        }))
        .unwrap())
    }
}

#[derive(Clone, Debug)]
enum Op {
    PutCurrent {
        key: String,
        bytes: Vec<u8>,
    },
    PutWrongGen {
        key: String,
        expected: Option<u64>,
        bytes: Vec<u8>,
    },
    DeleteCurrent {
        key: String,
    },
    DeleteWrongGen {
        key: String,
        expected: u64,
    },
    Get {
        key: String,
    },
    Scan {
        prefix: String,
    },
}

fn key_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("rec/v1/t0/a".to_owned()),
        Just("rec/v1/t0/b".to_owned()),
        Just("rec/v1/t1/a".to_owned()),
        Just("rec/v1/t1/special_%_*_?".to_owned()),
        Just("other/key".to_owned()),
    ]
}

fn prefix_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("rec/v1/".to_owned()),
        Just("rec/v1/t0/".to_owned()),
        Just("rec/v1/t1/".to_owned()),
        Just("other/".to_owned()),
        Just("missing/".to_owned()),
    ]
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (
            key_strategy(),
            proptest::collection::vec(any::<u8>(), 0..=64)
        )
            .prop_map(|(key, bytes)| Op::PutCurrent { key, bytes }),
        (
            key_strategy(),
            prop_oneof![Just(None), (0u64..=10).prop_map(Some)],
            proptest::collection::vec(any::<u8>(), 0..=32),
        )
            .prop_map(|(key, expected, bytes)| Op::PutWrongGen {
                key,
                expected,
                bytes
            }),
        key_strategy().prop_map(|key| Op::DeleteCurrent { key }),
        (key_strategy(), 0u64..=10)
            .prop_map(|(key, expected)| Op::DeleteWrongGen { key, expected }),
        key_strategy().prop_map(|key| Op::Get { key }),
        prefix_strategy().prop_map(|prefix| Op::Scan { prefix }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn turso_backend_matches_memory_backend_model(
        ops in proptest::collection::vec(op_strategy(), 1..=24),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec.sqlite");
        let mut turso = TursoRecordBackend::open(SqliteTransport::open(&db_path)).unwrap();
        let mut mem = MemoryBackend::default();

        for op in ops {
            match op {
                Op::PutCurrent { key, bytes } => {
                    let cur_mem = mem.get(&key).unwrap().map(|v| v.generation);
                    let cur_turso = turso.get(&key).unwrap().map(|v| v.generation);
                    prop_assert_eq!(cur_turso, cur_mem);
                    let r_mem = mem.put(&key, cur_mem, bytes.clone());
                    let r_turso = turso.put(&key, cur_turso, bytes);
                    prop_assert_eq!(r_turso, r_mem);
                }
                Op::PutWrongGen { key, expected, bytes } => {
                    let r_mem = mem.put(&key, expected, bytes.clone());
                    let r_turso = turso.put(&key, expected, bytes);
                    prop_assert_eq!(r_turso, r_mem);
                }
                Op::DeleteCurrent { key } => {
                    let cur_mem = mem.get(&key).unwrap().map(|v| v.generation);
                    let cur_turso = turso.get(&key).unwrap().map(|v| v.generation);
                    prop_assert_eq!(cur_turso, cur_mem);
                    if let Some(gen_val) = cur_mem {
                        prop_assert_eq!(turso.delete(&key, gen_val), mem.delete(&key, gen_val));
                    }
                }
                Op::DeleteWrongGen { key, expected } => {
                    prop_assert_eq!(turso.delete(&key, expected), mem.delete(&key, expected));
                }
                Op::Get { key } => {
                    prop_assert_eq!(turso.get(&key), mem.get(&key));
                }
                Op::Scan { prefix } => {
                    prop_assert_eq!(turso.scan(&prefix), mem.scan(&prefix));
                }
            }
        }

        // Verify close/reopen persistence matches final MemoryBackend state.
        drop(turso);
        let reopened = TursoRecordBackend::open(SqliteTransport::open(&db_path)).unwrap();
        prop_assert_eq!(reopened.scan(""), mem.scan(""));
    }

    #[test]
    fn failed_transaction_rolls_back_all_writes(
        entries in proptest::collection::vec((key_strategy(), proptest::collection::vec(any::<u8>(), 0..=48)), 1..=6),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rollback.sqlite");
        let mut turso = TursoRecordBackend::open(SqliteTransport::open(&db_path)).unwrap();
        let before = turso.scan("").unwrap();

        let res: Result<(), StoreError> = turso.transaction(|backend| {
            for (key, bytes) in &entries {
                let expected = backend.get(key)?.map(|v| v.generation);
                backend.put(key, expected, bytes.clone())?;
            }
            Err(StoreError::Stale)
        });
        prop_assert_eq!(res, Err(StoreError::Stale));
        prop_assert_eq!(turso.scan("").unwrap(), before);
    }
}
