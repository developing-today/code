//! Property-based tests for `id_store::recommendation_turso_store` invariants.

use std::sync::{Arc, Mutex};

use base64::Engine;
use id_core::id_shape::DIGEST_BYTES;
use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError, Versioned};

/// `pages_prefix` is `pub(crate)` (src/recommendation_store.rs:631), so
/// the test pins the storage key layout it builds on: `tenant_space` is
/// `"rec/v1/"` (SNAPSHOT_SPACE, :93) + hex(tenant) + `/` (:623-625) and
/// `pages_prefix` appends `p/` + hex(digest) + `/` (:631-633).
fn pages_prefix(tenant: &str, digest: &[u8; DIGEST_BYTES]) -> String {
    format!("rec/v1/{}/p/{}/", hex::encode(tenant), hex::encode(digest))
}
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};
use proptest::prelude::*;
use serde_json::{Value as Json, json};

#[derive(Clone, Debug)]
struct InMemorySqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
    fail_on_sql: Arc<Mutex<Option<&'static str>>>,
}

impl InMemorySqliteTransport {
    fn open() -> Result<Self, TestCaseError> {
        let conn = rusqlite::Connection::open_in_memory()
            .map_err(|err| TestCaseError::fail(format!("open_in_memory failed: {err}")))?;
        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            fail_on_sql: Arc::new(Mutex::new(None)),
        })
    }

    fn inject_fault(&self, sql: &'static str) -> Result<(), TestCaseError> {
        let mut guard = self
            .fail_on_sql
            .lock()
            .map_err(|_| TestCaseError::fail("fault mutex poisoned"))?;
        *guard = Some(sql);
        Ok(())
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
            Ok(prep) => prep,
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
            Ok(q) => q,
            Err(err) => {
                return json!({
                    "type": "error",
                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                });
            }
        };
        let mut rows = Vec::new();
        loop {
            match query.next() {
                Ok(Some(row)) => {
                    let mut values = Vec::with_capacity(column_count);
                    for index in 0..column_count {
                        let val = row
                            .get::<_, rusqlite::types::Value>(index)
                            .unwrap_or(rusqlite::types::Value::Null);
                        values.push(Self::protocol_value(val));
                    }
                    rows.push(Json::Array(values));
                }
                Ok(None) => break,
                Err(err) => {
                    return json!({
                        "type": "error",
                        "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                    });
                }
            }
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

impl PipelineTransport for InMemorySqliteTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let request: Json =
            serde_json::from_slice(body).map_err(|err| TursoError::Protocol(err.to_string()))?;
        let db = self
            .db
            .lock()
            .map_err(|_| TursoError::Protocol("db mutex poisoned".to_owned()))?;
        let requests = request
            .get("requests")
            .and_then(Json::as_array)
            .ok_or_else(|| TursoError::Protocol("missing requests array".to_owned()))?;
        let mut results = Vec::with_capacity(requests.len());
        for item in requests {
            match item.get("type").and_then(Json::as_str) {
                Some("execute") => {
                    let stmt = item.get("stmt").cloned().unwrap_or(Json::Null);
                    let mut fault = self
                        .fail_on_sql
                        .lock()
                        .map_err(|_| TursoError::Protocol("fault mutex poisoned".to_owned()))?;
                    if fault.is_some_and(|target| {
                        stmt.get("sql").and_then(Json::as_str) == Some(target)
                    }) {
                        let _ = fault.take();
                        return Err(TursoError::Protocol("injected transport fault".to_owned()));
                    }
                    drop(fault);
                    results.push(Self::execute_stmt(&db, &stmt));
                }
                Some("close") => {
                    results.push(json!({
                        "type": "ok",
                        "response": {"type": "close"},
                    }));
                }
                other => {
                    return Err(TursoError::Protocol(format!(
                        "unexpected request type {other:?}"
                    )));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "audit-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

#[derive(Debug, Clone)]
enum Op {
    Put {
        key: String,
        bytes: Vec<u8>,
        use_current_gen: bool,
    },
    Delete {
        key: String,
        use_current_gen: bool,
    },
}

fn key_strategy() -> impl Strategy<Value = String> {
    prop_oneof!["[a-z]{1,4}/[a-z0-9]{1,6}", "rec/v1/aa/s/[a-z0-9]{1,6}",]
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (
            key_strategy(),
            prop::collection::vec(any::<u8>(), 0..48),
            any::<bool>()
        )
            .prop_map(|(key, bytes, use_current_gen)| Op::Put {
                key,
                bytes,
                use_current_gen,
            },),
        (key_strategy(), any::<bool>()).prop_map(|(key, use_current_gen)| Op::Delete {
            key,
            use_current_gen,
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn turso_backend_matches_memory_backend_oracle_across_operations(
        ops in prop::collection::vec(op_strategy(), 1..20),
        scan_prefix in prop_oneof![Just(String::new()), Just("rec/v1/".to_owned()), "[a-z]{1,2}"],
    ) {
        let transport = InMemorySqliteTransport::open()?;
        let mut turso = TursoRecordBackend::open(transport)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        let mut mem = MemoryBackend::default();

        for op in ops {
            match op {
                Op::Put { key, bytes, use_current_gen } => {
                    let cur = mem
                        .get(&key)
                        .map_err(|err| TestCaseError::fail(format!("mem get failed: {err}")))?;
                    let expected = if use_current_gen {
                        cur.map(|v| v.generation)
                    } else {
                        Some(cur.map_or(999, |v| v.generation.saturating_add(7)))
                    };
                    let m_res = mem.put(&key, expected, bytes.clone());
                    let t_res = turso.put(&key, expected, bytes);
                    match (m_res, t_res) {
                        (Ok(mg), Ok(tg)) => prop_assert_eq!(mg, tg),
                        (Err(StoreError::Stale), Err(StoreError::Stale)) => {}
                        (other_m, other_t) => {
                            return Err(TestCaseError::fail(format!(
                                "put mismatch: mem={other_m:?}, turso={other_t:?}"
                            )));
                        }
                    }
                    let m_after = mem
                        .get(&key)
                        .map_err(|err| TestCaseError::fail(format!("mem get failed: {err}")))?;
                    let t_after = turso
                        .get(&key)
                        .map_err(|err| TestCaseError::fail(format!("turso get failed: {err}")))?;
                    prop_assert_eq!(m_after, t_after);
                }
                Op::Delete { key, use_current_gen } => {
                    let cur = mem
                        .get(&key)
                        .map_err(|err| TestCaseError::fail(format!("mem get failed: {err}")))?;
                    let expected = if use_current_gen {
                        cur.map_or(0, |v| v.generation)
                    } else {
                        cur.map_or(42, |v| v.generation.saturating_add(5))
                    };
                    let m_res = mem.delete(&key, expected);
                    let t_res = turso.delete(&key, expected);
                    match (m_res, t_res) {
                        (Ok(()), Ok(())) => {}
                        (Err(StoreError::Stale), Err(StoreError::Stale)) => {}
                        (other_m, other_t) => {
                            return Err(TestCaseError::fail(format!(
                                "delete mismatch: mem={other_m:?}, turso={other_t:?}"
                            )));
                        }
                    }
                }
            }
        }

        let m_scan = mem
            .scan(&scan_prefix)
            .map_err(|err| TestCaseError::fail(format!("mem scan failed: {err}")))?;
        let t_scan = turso
            .scan(&scan_prefix)
            .map_err(|err| TestCaseError::fail(format!("turso scan failed: {err}")))?;
        prop_assert_eq!(m_scan, t_scan);
    }

    #[test]
    fn transaction_rollback_restores_records_and_generation_counter(
        key_a in key_strategy(),
        key_b in key_strategy(),
        bytes_a in prop::collection::vec(any::<u8>(), 0..32),
        bytes_b in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(key_a != key_b);
        let transport = InMemorySqliteTransport::open()?;
        let mut backend = TursoRecordBackend::open(transport)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let gen1 = backend
            .put(&key_a, None, bytes_a)
            .map_err(|err| TestCaseError::fail(format!("seed put failed: {err}")))?;
        let before = backend
            .scan("")
            .map_err(|err| TestCaseError::fail(format!("scan failed: {err}")))?;

        let tx_res: Result<(), StoreError> = backend.transaction(|tx| {
            let _ = tx.put(&key_b, None, bytes_b.clone())?;
            Err(StoreError::Stale)
        });
        prop_assert!(matches!(tx_res, Err(StoreError::Stale)));

        let after = backend
            .scan("")
            .map_err(|err| TestCaseError::fail(format!("scan after rollback failed: {err}")))?;
        prop_assert_eq!(before, after);

        let gen2 = backend
            .put(&key_b, None, bytes_b)
            .map_err(|err| TestCaseError::fail(format!("post-rollback put failed: {err}")))?;
        prop_assert_eq!(gen2, gen1.saturating_add(1));
    }

    #[test]
    fn nested_transaction_rejected_and_session_recovers_after_rollback(
        key in key_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let transport = InMemorySqliteTransport::open()?;
        let mut backend = TursoRecordBackend::open(transport)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let nested_res: Result<(), StoreError> = backend.transaction(|outer| {
            outer.transaction(|_inner| Ok(()))
        });
        prop_assert!(matches!(nested_res, Err(StoreError::Unavailable)));

        let generation = backend
            .put(&key, None, payload.clone())
            .map_err(|err| TestCaseError::fail(format!("put after rollback failed: {err}")))?;
        let fetched = backend
            .get(&key)
            .map_err(|err| TestCaseError::fail(format!("get failed: {err}")))?;
        prop_assert_eq!(
            fetched,
            Some(Versioned {
                generation,
                bytes: payload,
            })
        );
    }

    #[test]
    fn commit_failure_poisons_backend_for_all_subsequent_calls(
        key in key_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        let transport = InMemorySqliteTransport::open()?;
        let mut backend = TursoRecordBackend::open(transport.clone())
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        transport.inject_fault("COMMIT")?;
        let res = backend.transaction(|tx| tx.put(&key, None, payload.clone()));
        prop_assert!(matches!(res, Err(StoreError::Unavailable)));

        prop_assert!(matches!(backend.get(&key), Err(StoreError::Unavailable)));
        prop_assert!(matches!(backend.scan(""), Err(StoreError::Unavailable)));
        prop_assert!(matches!(
            backend.retention_window("rec/v1/", None),
            Err(StoreError::Unavailable)
        ));
        prop_assert!(matches!(
            backend.put(&key, None, payload),
            Err(StoreError::Unavailable)
        ));
        prop_assert!(matches!(backend.delete(&key, 1), Err(StoreError::Unavailable)));
    }

    #[test]
    fn remove_pages_deletes_only_matching_tenant_and_digest_prefix(
        tenant in "[0-9a-f]{4,8}",
        digest_a in any::<[u8; DIGEST_BYTES]>(),
        digest_b in any::<[u8; DIGEST_BYTES]>(),
        count_a in 1usize..=5usize,
        count_b in 1usize..=5usize,
    ) {
        prop_assume!(digest_a != digest_b);
        let transport = InMemorySqliteTransport::open()?;
        let mut backend = TursoRecordBackend::open(transport)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let prefix_a = pages_prefix(&tenant, &digest_a);
        let prefix_b = pages_prefix(&tenant, &digest_b);

        for i in 0..count_a {
            let key = format!("{prefix_a}{i:04}");
            let _ = backend
                .put(&key, None, vec![1u8, 2u8])
                .map_err(|err| TestCaseError::fail(format!("put a failed: {err}")))?;
        }
        for i in 0..count_b {
            let key = format!("{prefix_b}{i:04}");
            let _ = backend
                .put(&key, None, vec![3u8, 4u8])
                .map_err(|err| TestCaseError::fail(format!("put b failed: {err}")))?;
        }

        let removed = backend
            .remove_pages(&tenant, &digest_a)
            .map_err(|err| TestCaseError::fail(format!("remove_pages failed: {err}")))?;
        prop_assert_eq!(removed, count_a);

        let left_a = backend
            .scan(&prefix_a)
            .map_err(|err| TestCaseError::fail(format!("scan a failed: {err}")))?;
        let left_b = backend
            .scan(&prefix_b)
            .map_err(|err| TestCaseError::fail(format!("scan b failed: {err}")))?;
        prop_assert!(left_a.is_empty());
        prop_assert_eq!(left_b.len(), count_b);
    }

    #[test]
    fn retention_window_pagination_and_cursor_validation(
        suffixes in prop::collection::btree_set("[a-z0-9]{1,8}", 1..10),
    ) {
        let transport = InMemorySqliteTransport::open()?;
        let mut backend = TursoRecordBackend::open(transport)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let prefix = "custom/p/";
        for suffix in &suffixes {
            let key = format!("{prefix}{suffix}");
            let _ = backend
                .put(&key, None, suffix.as_bytes().to_vec())
                .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;
        }

        let expected = backend
            .scan(prefix)
            .map_err(|err| TestCaseError::fail(format!("scan failed: {err}")))?;

        let mut collected = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..16 {
            let page = backend
                .retention_window(prefix, cursor.as_deref())
                .map_err(|err| TestCaseError::fail(format!("retention_window failed: {err}")))?;
            if page.is_empty() {
                break;
            }
            cursor = page.last().map(|(k, _)| k.clone());
            collected.extend(page);
        }
        prop_assert_eq!(collected, expected);

        let bad_cursor = backend.retention_window(prefix, Some("other/p/a"));
        prop_assert!(matches!(
            bad_cursor,
            Err(StoreError::Corrupt("retention cursor"))
        ));

        let empty_prefix = backend.retention_window("", None);
        prop_assert!(matches!(
            empty_prefix,
            Err(StoreError::Corrupt("retention prefix"))
        ));
    }
}
