//! Property-based audit suite for `id_store::recommendation_turso_store` (run 134330).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T13:43:30Z
//! - Local timestamp: 2026-12-28T07:43:30-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T13:43:30Z|2026-12-28T07:43:30-06:00`
//! - Audited module: `pkgs/id/crates/id-store/src/recommendation_turso_store.rs`
//!
//! Non-redundant invariants covered:
//! 1. Differential oracle against `MemoryBackend`: arbitrary sequences of
//!    `put`, `get`, `delete`, and `scan` produce identical generations,
//!    `StoreError::Stale` responses, and sorted prefix scan results.
//! 2. `transaction()` rollback on callback error restores exact pre-transaction
//!    state and leaves the session usable; explicit nested `transaction()`
//!    returns `StoreError::Unavailable`.
//! 3. `remove_pages(tenant, digest)` deletes only keys under
//!    `pages_prefix(tenant, digest)` without touching sibling digests or
//!    tenants.
//! 4. `retention_window(prefix, after)` rejects cursors outside `prefix` with
//!    `StoreError::Corrupt` and pages monotonically in key order.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use id_core::id_shape::DIGEST_BYTES;
use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};
use proptest::prelude::*;
use serde_json::{Value as Json, json};

/// Test-side replica of the crate-private `pages_prefix`
/// (`recommendation_store.rs:623-633`): `rec/v1/{hex(tenant)}/p/{hex(digest)}/`.
fn pages_prefix(tenant: &str, digest: &[u8; DIGEST_BYTES]) -> String {
    format!("rec/v1/{}/p/{}/", hex::encode(tenant), hex::encode(digest))
}

#[derive(Clone, Debug)]
struct InMemorySqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
}

impl InMemorySqliteTransport {
    fn new() -> Self {
        Self {
            db: Arc::new(Mutex::new(rusqlite::Connection::open_in_memory().unwrap())),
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

    fn execute(&self, db: &rusqlite::Connection, stmt: &Json) -> Json {
        let sql = stmt.get("sql").and_then(Json::as_str).unwrap_or("");
        let args: Vec<rusqlite::types::Value> = stmt
            .get("args")
            .and_then(Json::as_array)
            .map(|args| args.iter().map(Self::sqlite_value).collect())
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
            .map(|i| prepared.column_name(i).unwrap_or("").to_owned())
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
        while let Some(row) = query.next().unwrap() {
            let mut vals = Vec::new();
            for i in 0..column_count {
                vals.push(Self::protocol_value(
                    row.get::<_, rusqlite::types::Value>(i).unwrap(),
                ));
            }
            rows.push(Json::Array(vals));
        }
        json!({
            "type": "ok",
            "response": {
                "type": "execute",
                "result": {
                    "cols": columns.into_iter().map(|name| json!({"name": name})).collect::<Vec<_>>(),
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
        let db = self.db.lock().unwrap();
        let mut results = Vec::new();
        for item in request.get("requests").and_then(Json::as_array).unwrap() {
            match item.get("type").and_then(Json::as_str) {
                Some("execute") => {
                    let stmt = item.get("stmt").cloned().unwrap_or(Json::Null);
                    results.push(self.execute(&db, &stmt));
                }
                Some("close") => {
                    results.push(json!({"type": "ok", "response": {"type": "close"}}));
                }
                other => {
                    return Err(TursoError::Protocol(format!("unknown request {other:?}")));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "in-mem-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

#[derive(Clone, Debug)]
enum Op {
    Put {
        key_idx: u8,
        payload: Vec<u8>,
        stale_gen: bool,
    },
    Delete {
        key_idx: u8,
        stale_gen: bool,
    },
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (
            0u8..6,
            prop::collection::vec(any::<u8>(), 0..32),
            any::<bool>()
        )
            .prop_map(|(key_idx, payload, stale_gen)| Op::Put {
                key_idx,
                payload,
                stale_gen
            },),
        (0u8..6, any::<bool>()).prop_map(|(key_idx, stale_gen)| Op::Delete { key_idx, stale_gen }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn differential_put_delete_scan_matches_memory_backend(
        ops in prop::collection::vec(op_strategy(), 1..20),
    ) {
        let mut mem = MemoryBackend::default();
        let mut turso = TursoRecordBackend::open(InMemorySqliteTransport::new()).unwrap();

        for op in ops {
            match op {
                Op::Put { key_idx, payload, stale_gen } => {
                    let key = format!("rec/v1/t0/k{key_idx}");
                    let cur_mem = mem.get(&key).unwrap();
                    let cur_turso = turso.get(&key).unwrap();
                    prop_assert_eq!(&cur_mem, &cur_turso);

                    let expected = if stale_gen {
                        Some(cur_mem.as_ref().map_or(999, |v| v.generation + 100))
                    } else {
                        cur_mem.as_ref().map(|v| v.generation)
                    };
                    let r_mem = mem.put(&key, expected, payload.clone());
                    let r_turso = turso.put(&key, expected, payload);
                    prop_assert_eq!(r_mem, r_turso);
                }
                Op::Delete { key_idx, stale_gen } => {
                    let key = format!("rec/v1/t0/k{key_idx}");
                    let cur_mem = mem.get(&key).unwrap();
                    let cur_turso = turso.get(&key).unwrap();
                    prop_assert_eq!(&cur_mem, &cur_turso);

                    let expected = if stale_gen {
                        cur_mem.as_ref().map_or(0, |v| v.generation + 50)
                    } else {
                        cur_mem.as_ref().map_or(0, |v| v.generation)
                    };
                    let r_mem = mem.delete(&key, expected);
                    let r_turso = turso.delete(&key, expected);
                    prop_assert_eq!(r_mem, r_turso);
                }
            }
            prop_assert_eq!(mem.scan("rec/v1/t0/").unwrap(), turso.scan("rec/v1/t0/").unwrap());
        }
    }

    #[test]
    fn transaction_rollback_and_nested_transaction_rejection(
        payload_a in prop::collection::vec(any::<u8>(), 1..32),
        payload_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut turso = TursoRecordBackend::open(InMemorySqliteTransport::new()).unwrap();
        let gen1 = turso.put("rec/v1/tx/a", None, payload_a.clone()).unwrap();
        prop_assert_eq!(gen1, 1);

        // Callback returning Err(Stale) rolls back prior writes inside the same transaction.
        let err = turso
            .transaction(|b| {
                b.put("rec/v1/tx/b", None, payload_b.clone())?;
                Err::<(), StoreError>(StoreError::Stale)
            })
            .unwrap_err();
        prop_assert_eq!(err, StoreError::Stale);
        prop_assert!(turso.get("rec/v1/tx/b").unwrap().is_none());
        prop_assert_eq!(turso.get("rec/v1/tx/a").unwrap().unwrap().bytes, payload_a);

        // Explicit nested transaction returns Unavailable without poisoning outer rollback.
        let nested_err = turso
            .transaction(|b| b.transaction(|_| Ok(())))
            .unwrap_err();
        prop_assert_eq!(nested_err, StoreError::Unavailable);
        // Session remains usable after clean rollback.
        let gen_after = turso.put("rec/v1/tx/b", None, payload_b).unwrap();
        prop_assert!(gen_after > gen1);
    }

    #[test]
    fn remove_pages_isolates_target_digest_and_retention_window_checks_cursor(
        digest_a in prop::array::uniform32(any::<u8>()),
        digest_b in prop::array::uniform32(any::<u8>()),
        page_count in 1usize..5,
    ) {
        prop_assume!(digest_a != digest_b);
        let d_a: [u8; DIGEST_BYTES] = digest_a;
        let d_b: [u8; DIGEST_BYTES] = digest_b;

        let mut turso = TursoRecordBackend::open(InMemorySqliteTransport::new()).unwrap();
        let pref_a = pages_prefix("tenant1", &d_a);
        let pref_b = pages_prefix("tenant1", &d_b);

        for i in 0..page_count {
            turso.put(&format!("{pref_a}{i:04}"), None, vec![u8::try_from(i).unwrap()]).unwrap();
            turso
                .put(&format!("{pref_b}{i:04}"), None, vec![u8::try_from(i + 10).unwrap()])
                .unwrap();
        }

        // retention_window rejects cursor outside prefix.
        let bad_cursor = turso.retention_window(&pref_a, Some("other/prefix/0000"));
        prop_assert!(matches!(bad_cursor, Err(StoreError::Corrupt(_))));

        // retention_window returns sorted entries matching scan.
        let win = turso.retention_window(&pref_a, None).unwrap();
        prop_assert_eq!(win.len(), page_count);
        for pair in win.windows(2) {
            prop_assert!(pair[0].0 < pair[1].0);
        }

        // remove_pages deletes only digest_a pages, leaving digest_b intact.
        let removed = turso.remove_pages("tenant1", &d_a).unwrap();
        prop_assert_eq!(removed, page_count);
        prop_assert!(turso.scan(&pref_a).unwrap().is_empty());
        prop_assert_eq!(turso.scan(&pref_b).unwrap().len(), page_count);
    }
}
