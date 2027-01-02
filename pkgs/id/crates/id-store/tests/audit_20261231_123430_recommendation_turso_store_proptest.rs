//! Property-based tests for `id_store::recommendation_turso_store::TursoRecordBackend`:
//! model equivalence with `MemoryBackend`, atomic transaction commit/rollback,
//! nested transaction rejection, `retention_window` cursor/namespace parity and
//! empty-prefix rejection, `remove_pages` scoping, and poisoned-transaction
//! permanent unavailability (Refs #9140, #18781, #25959).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError, Versioned};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};
use proptest::prelude::*;
use rusqlite::types::Value as SqliteValue;
use serde_json::{Value as Json, json};

fn err_case(err: impl fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

#[derive(Clone, Debug)]
struct SqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
    fail_on_call: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}

impl SqliteTransport {
    fn open() -> Result<Self, TestCaseError> {
        let conn = rusqlite::Connection::open_in_memory().map_err(err_case)?;
        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            fail_on_call: Arc::new(AtomicUsize::new(0)),
            calls: Arc::new(AtomicUsize::new(0)),
        })
    }

    fn fail_after(&self, remaining_ok_calls: usize) {
        let current = self.calls.load(Ordering::SeqCst);
        self.fail_on_call.store(
            current.saturating_add(remaining_ok_calls).saturating_add(1),
            Ordering::SeqCst,
        );
    }

    fn clear_fault(&self) {
        self.fail_on_call.store(0, Ordering::SeqCst);
    }

    fn sqlite_value(value: &Json) -> SqliteValue {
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

    fn protocol_value(value: SqliteValue) -> Json {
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
        let args: Vec<SqliteValue> = stmt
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
        let cols: Vec<Json> = (0..column_count)
            .map(|idx| {
                let name = prepared.column_name(idx).unwrap_or("");
                json!({"name": name})
            })
            .collect();
        let query_res = prepared.query_map(rusqlite::params_from_iter(args), |row| {
            let mut out = Vec::with_capacity(column_count);
            for idx in 0..column_count {
                let val: SqliteValue = row.get(idx)?;
                out.push(Self::protocol_value(val));
            }
            Ok(Json::Array(out))
        });
        let rows_iter = match query_res {
            Ok(iter) => iter,
            Err(err) => {
                return json!({
                    "type": "error",
                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
                });
            }
        };
        let mut rows = Vec::new();
        for item in rows_iter {
            match item {
                Ok(row_json) => rows.push(row_json),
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
                    "cols": cols,
                    "rows": rows,
                    "affected_row_count": 0,
                    "last_insert_rowid": db.last_insert_rowid(),
                },
            },
        })
    }
}

impl PipelineTransport for SqliteTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let call_num = self.calls.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        let fail_target = self.fail_on_call.load(Ordering::SeqCst);
        if fail_target != 0 && call_num >= fail_target {
            return Err(TursoError::Transport(
                "injected transport failure".to_owned(),
            ));
        }
        let parsed: Json =
            serde_json::from_slice(body).map_err(|err| TursoError::Protocol(err.to_string()))?;
        let requests = parsed
            .get("requests")
            .and_then(Json::as_array)
            .ok_or_else(|| TursoError::Protocol("missing requests array".to_owned()))?;
        let db = self
            .db
            .lock()
            .map_err(|_| TursoError::Transport("sqlite mutex poisoned".to_owned()))?;
        let mut results = Vec::with_capacity(requests.len());
        for req in requests {
            match req.get("type").and_then(Json::as_str) {
                Some("execute") => {
                    if let Some(stmt) = req.get("stmt") {
                        results.push(Self::execute_stmt(&db, stmt));
                    } else {
                        results.push(json!({
                            "type": "error",
                            "error": {"message": "missing stmt", "code": "PROTOCOL"},
                        }));
                    }
                }
                Some("close") => {
                    results.push(json!({"type": "ok", "response": {"type": "close"}}));
                }
                _ => {
                    results.push(json!({
                        "type": "error",
                        "error": {"message": "unsupported request type", "code": "PROTOCOL"},
                    }));
                }
            }
        }
        serde_json::to_vec(&json!({"results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

#[derive(Clone, Debug)]
enum ModelOp {
    Put {
        key: String,
        use_actual_rev: bool,
        wrong_rev: Option<u64>,
        payload: Vec<u8>,
    },
    Delete {
        key: String,
        use_actual_rev: bool,
        wrong_rev: u64,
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
        "[a-c]/[0-3]{1,2}",
        "snap/v1/t[0-2]/s/[0-9a-f]{4}",
        "hist/v1/t[0-2]/[0-3]{1,2}",
    ]
}

fn op_strategy() -> impl Strategy<Value = ModelOp> {
    prop_oneof![
        (
            key_strategy(),
            any::<bool>(),
            proptest::option::of(0u64..16u64),
            proptest::collection::vec(any::<u8>(), 0..32),
        )
            .prop_map(|(key, use_actual_rev, wrong_rev, payload)| ModelOp::Put {
                key,
                use_actual_rev,
                wrong_rev,
                payload,
            }),
        (key_strategy(), any::<bool>(), 0u64..16u64).prop_map(
            |(key, use_actual_rev, wrong_rev)| ModelOp::Delete {
                key,
                use_actual_rev,
                wrong_rev,
            },
        ),
        key_strategy().prop_map(|key| ModelOp::Get { key }),
        prop_oneof![
            Just(String::new()),
            Just("a/".to_owned()),
            Just("snap/v1/".to_owned()),
            Just("hist/v1/".to_owned()),
        ]
        .prop_map(|prefix| ModelOp::Scan { prefix }),
    ]
}

fn drain_retention<B: RecordBackend>(
    backend: &B,
    prefix: &str,
) -> Result<Vec<(String, Versioned)>, StoreError> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let batch = backend.retention_window(prefix, cursor.as_deref())?;
        if batch.is_empty() {
            break;
        }
        if let Some((last_key, _)) = batch.last() {
            cursor = Some(last_key.clone());
        }
        out.extend(batch);
    }
    Ok(out)
}

fn hex_digest(digest: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_model_equivalence_put_get_delete_scan(
        ops in proptest::collection::vec(op_strategy(), 1..30)
    ) {
        let transport = SqliteTransport::open()?;
        let mut turso = TursoRecordBackend::open(transport).map_err(err_case)?;
        let mut mem = MemoryBackend::new();
        let mut prev_rev = 0u64;

        for op in ops {
            match op {
                ModelOp::Put { key, use_actual_rev, wrong_rev, payload } => {
                    let expected = if use_actual_rev {
                        mem.get(&key).map_err(err_case)?.map(|v| v.generation)
                    } else {
                        wrong_rev
                    };
                    let res_mem = mem.put(&key, expected, payload.clone());
                    let res_turso = turso.put(&key, expected, payload);
                    match (res_mem, res_turso) {
                        (Ok(rev_mem), Ok(rev_turso)) => {
                            prop_assert_eq!(rev_turso, rev_mem);
                            prop_assert!(rev_turso > prev_rev);
                            prev_rev = rev_turso;
                        }
                        (Err(StoreError::Stale), Err(StoreError::Stale)) => {}
                        (other_mem, other_turso) => {
                            return Err(TestCaseError::fail(format!(
                                "put mismatch: mem={other_mem:?} turso={other_turso:?}"
                            )));
                        }
                    }
                }
                ModelOp::Delete { key, use_actual_rev, wrong_rev } => {
                    let expected = if use_actual_rev {
                        mem.get(&key)
                            .map_err(err_case)?
                            .map_or(wrong_rev, |v| v.generation)
                    } else {
                        wrong_rev
                    };
                    let res_mem = mem.delete(&key, expected);
                    let res_turso = turso.delete(&key, expected);
                    match (res_mem, res_turso) {
                        (Ok(()), Ok(())) | (Err(StoreError::Stale), Err(StoreError::Stale)) => {}
                        (other_mem, other_turso) => {
                            return Err(TestCaseError::fail(format!(
                                "delete mismatch: mem={other_mem:?} turso={other_turso:?}"
                            )));
                        }
                    }
                }
                ModelOp::Get { key } => {
                    let got_mem = mem.get(&key).map_err(err_case)?;
                    let got_turso = turso.get(&key).map_err(err_case)?;
                    prop_assert_eq!(got_turso, got_mem);
                }
                ModelOp::Scan { prefix } => {
                    let scan_mem = mem.scan(&prefix).map_err(err_case)?;
                    let scan_turso = turso.scan(&prefix).map_err(err_case)?;
                    prop_assert_eq!(scan_turso, scan_mem);
                }
            }
        }
        let final_mem = mem.scan("").map_err(err_case)?;
        let final_turso = turso.scan("").map_err(err_case)?;
        prop_assert_eq!(final_turso, final_mem);
    }

    #[test]
    fn prop_transaction_commit_rollback_and_nested_rejection(
        initial in proptest::collection::btree_map("k/[a-d]", proptest::collection::vec(any::<u8>(), 1..16), 1..6),
        updates in proptest::collection::btree_map("k/[a-f]", proptest::collection::vec(any::<u8>(), 1..16), 1..5),
        should_abort in any::<bool>(),
    ) {
        let transport = SqliteTransport::open()?;
        let mut turso = TursoRecordBackend::open(transport).map_err(err_case)?;

        for (k, v) in &initial {
            turso.put(k, None, v.clone()).map_err(err_case)?;
        }
        let before = turso.scan("").map_err(err_case)?;

        // Nested transactions must fail with Unavailable without running inner closure.
        let mut inner_ran = false;
        let nested_res = turso.transaction(|tx| {
            let nested = tx.transaction(|_| {
                inner_ran = true;
                Ok(())
            });
            match nested {
                Err(StoreError::Unavailable) => Ok(()),
                _other => Err(StoreError::Corrupt("unexpected nested outcome")),
            }
        });
        prop_assert!(nested_res.is_ok());
        prop_assert!(!inner_ran);

        let tx_res: Result<(), StoreError> = turso.transaction(|tx| {
            for (k, v) in &updates {
                let current_rev = tx.get(k)?.map(|row| row.generation);
                tx.put(k, current_rev, v.clone())?;
            }
            if should_abort {
                Err(StoreError::Stale)
            } else {
                Ok(())
            }
        });

        let after = turso.scan("").map_err(err_case)?;
        if should_abort {
            prop_assert!(matches!(tx_res, Err(StoreError::Stale)));
            prop_assert_eq!(after, before);
        } else {
            prop_assert!(tx_res.is_ok());
            let mut expected: BTreeMap<String, Vec<u8>> = initial;
            for (k, v) in updates {
                expected.insert(k, v);
            }
            let actual: BTreeMap<String, Vec<u8>> = after
                .into_iter()
                .map(|(k, v)| (k, v.bytes))
                .collect();
            prop_assert_eq!(actual, expected);
        }
    }

    #[test]
    fn prop_retention_window_matches_memory_and_rejects_empty_prefix(
        parent_ids in proptest::collection::btree_set("[0-9a-f]{4}", 1..8),
        page_ids in proptest::collection::btree_set("[0-9a-f]{4}", 1..6),
        hist_ids in proptest::collection::btree_set("[a-z]{2,4}", 1..6),
    ) {
        let transport = SqliteTransport::open()?;
        let mut turso = TursoRecordBackend::open(transport).map_err(err_case)?;
        let mut mem = MemoryBackend::new();

        for id in &parent_ids {
            let key = format!("snap/v1/tenantA/s/{id}");
            mem.put(&key, None, b"parent".to_vec()).map_err(err_case)?;
            turso.put(&key, None, b"parent".to_vec()).map_err(err_case)?;
        }
        for id in &page_ids {
            let key = format!("snap/v1/tenantA/p/{id}/0001");
            mem.put(&key, None, b"page".to_vec()).map_err(err_case)?;
            turso.put(&key, None, b"page".to_vec()).map_err(err_case)?;
        }
        for id in &hist_ids {
            let key = format!("hist/v1/tenantA/{id}");
            mem.put(&key, None, b"hist".to_vec()).map_err(err_case)?;
            turso.put(&key, None, b"hist".to_vec()).map_err(err_case)?;
        }

        let snap_mem = drain_retention(&mem, "snap/v1/").map_err(err_case)?;
        let snap_turso = drain_retention(&turso, "snap/v1/").map_err(err_case)?;
        prop_assert_eq!(snap_turso, snap_mem);

        let hist_mem = drain_retention(&mem, "hist/v1/").map_err(err_case)?;
        let hist_turso = drain_retention(&turso, "hist/v1/").map_err(err_case)?;
        prop_assert_eq!(hist_turso, hist_mem);

        // Pin divergence: scan("") succeeds while retention_window("", None) returns Corrupt.
        let all_scan = turso.scan("").map_err(err_case)?;
        prop_assert_eq!(all_scan.len(), parent_ids.len() + page_ids.len() + hist_ids.len());
        let empty_ret = turso.retention_window("", None);
        prop_assert!(matches!(empty_ret, Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn prop_remove_pages_deletes_only_target_tenant_and_digest(
        target_byte in 1u8..200u8,
        other_byte in 201u8..=255u8,
        target_pages in 1usize..6usize,
        other_pages in 1usize..5usize,
    ) {
        let transport = SqliteTransport::open()?;
        let mut turso = TursoRecordBackend::open(transport).map_err(err_case)?;
        let target_digest = [target_byte; 32];
        let other_digest = [other_byte; 32];
        let target_hex = hex_digest(&target_digest);
        let other_hex = hex_digest(&other_digest);

        // Production key space is rec/v1/<hex(tenant)>/... (recommendation_store.rs
        // SNAPSHOT_SPACE + tenant_space): "t1" -> 7431, "t2" -> 7432.
        let parent_key = format!("rec/v1/7431/s/{target_hex}");
        turso.put(&parent_key, None, b"parent".to_vec()).map_err(err_case)?;
        for idx in 0..target_pages {
            let key = format!("rec/v1/7431/p/{target_hex}/{idx:04}");
            turso.put(&key, None, vec![target_byte]).map_err(err_case)?;
        }
        for idx in 0..other_pages {
            let key_same_tenant = format!("rec/v1/7431/p/{other_hex}/{idx:04}");
            let key_other_tenant = format!("rec/v1/7432/p/{target_hex}/{idx:04}");
            turso.put(&key_same_tenant, None, vec![other_byte]).map_err(err_case)?;
            turso.put(&key_other_tenant, None, vec![target_byte]).map_err(err_case)?;
        }

        let removed = turso
            .transaction(|tx| tx.remove_pages("t1", &target_digest))
            .map_err(err_case)?;
        prop_assert_eq!(removed, target_pages);

        let remaining_target = turso
            .scan(&format!("rec/v1/7431/p/{target_hex}/"))
            .map_err(err_case)?;
        prop_assert!(remaining_target.is_empty());
        prop_assert!(turso.get(&parent_key).map_err(err_case)?.is_some());
        prop_assert_eq!(
            turso
                .scan(&format!("rec/v1/7431/p/{other_hex}/"))
                .map_err(err_case)?
                .len(),
            other_pages
        );
        prop_assert_eq!(
            turso
                .scan(&format!("rec/v1/7432/p/{target_hex}/"))
                .map_err(err_case)?
                .len(),
            other_pages
        );
    }

    #[test]
    fn prop_transport_failure_on_tx_begin_poisons_backend(
        key in "k/[a-z]{1,4}",
        payload in proptest::collection::vec(any::<u8>(), 1..16),
    ) {
        let transport = SqliteTransport::open()?;
        let mut turso = TursoRecordBackend::open(transport.clone()).map_err(err_case)?;
        turso.put(&key, None, payload.clone()).map_err(err_case)?;

        // Fail the next transport call (BEGIN IMMEDIATE inside transaction).
        transport.fail_after(0);
        let failed = turso.transaction(|tx| {
            tx.put("k/other", None, payload.clone())?;
            Ok(())
        });
        prop_assert!(matches!(failed, Err(StoreError::Unavailable)));

        // Even after transport recovers, the poisoned backend stays permanently Unavailable.
        transport.clear_fault();
        prop_assert!(matches!(turso.get(&key), Err(StoreError::Unavailable)));
        prop_assert!(matches!(turso.scan("k/"), Err(StoreError::Unavailable)));
        prop_assert!(matches!(
            turso.retention_window("k/", None),
            Err(StoreError::Unavailable)
        ));
        prop_assert!(matches!(
            turso.put("k/new", None, payload),
            Err(StoreError::Unavailable)
        ));
        prop_assert!(matches!(turso.delete(&key, 1), Err(StoreError::Unavailable)));
    }
}
