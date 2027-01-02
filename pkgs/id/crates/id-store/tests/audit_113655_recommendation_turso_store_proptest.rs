//! Property-based and state-machine audit tests for
//! `id_store::recommendation_turso_store::TursoRecordBackend`
//! (Refs #18781, Refs #9140).
//!
//! Covers:
//! - Differential model equivalence against `MemoryBackend` over randomized
//!   `put`, `get`, `delete`, `scan`, committed transactions, and rolled-back
//!   transactions.
//! - Reopen durability of committed records and the monotonic generation
//!   counter across SQLite database reopen.
//! - Lexical `scan` prefix ordering with SQL `LIKE`/`GLOB` punctuation.
//! - `remove_pages` isolation across tenants, sibling digests, and parent/hold
//!   records.
//! - `retention_window` pagination, snapshot-parent vs. page filtering, and
//!   cursor/prefix validation.
//! - `delete` boundary behavior for `expected > i64::MAX`.
//! - Nested transaction rejection and fail-closed `Poisoned` connection state
//!   after ambiguous `COMMIT` transport failures.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use id_core::id_shape::DIGEST_BYTES;
use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError, Versioned};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tempfile::tempdir;

const SNAPSHOT_SPACE: &str = "rec/v1/";

#[derive(Clone, Debug)]
struct BoundaryFault {
    sql_prefix: &'static str,
    execute_first: bool,
}

#[derive(Clone, Debug)]
struct SqlitePipelineTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
    boundary_fault: Arc<Mutex<Option<BoundaryFault>>>,
}

impl SqlitePipelineTransport {
    fn in_memory() -> Result<Self, TestCaseError> {
        let conn = rusqlite::Connection::open_in_memory()
            .map_err(|err| TestCaseError::fail(format!("open_in_memory failed: {err}")))?;
        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            boundary_fault: Arc::new(Mutex::new(None)),
        })
    }

    fn open_file(path: &Path) -> Result<Self, TestCaseError> {
        let conn = rusqlite::Connection::open(path)
            .map_err(|err| TestCaseError::fail(format!("open file failed: {err}")))?;
        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            boundary_fault: Arc::new(Mutex::new(None)),
        })
    }

    fn arm_fault(
        &self,
        sql_prefix: &'static str,
        execute_first: bool,
    ) -> Result<(), TestCaseError> {
        let mut guard = self
            .boundary_fault
            .lock()
            .map_err(|err| TestCaseError::fail(format!("fault mutex poisoned: {err}")))?;
        *guard = Some(BoundaryFault {
            sql_prefix,
            execute_first,
        });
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
            SqliteValue::Integer(int) => {
                json!({"type": "integer", "value": format!("{int}")})
            }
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
            Ok(prepared) => prepared,
            Err(err) => {
                return json!({
                    "type": "error",
                    "error": {"message": format!("{err}"), "code": "SQLITE_ERROR"},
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
                    "error": {"message": format!("{err}"), "code": "SQLITE_ERROR"},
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
                    "error": {"message": format!("{err}"), "code": "SQLITE_ERROR"},
                });
            }
        };

        let mut rows = Vec::new();
        loop {
            match query.next() {
                Ok(Some(row)) => {
                    let mut values = Vec::with_capacity(column_count);
                    for index in 0..column_count {
                        let cell = match row.get::<_, rusqlite::types::Value>(index) {
                            Ok(val) => val,
                            Err(err) => {
                                return json!({
                                    "type": "error",
                                    "error": {"message": format!("{err}"), "code": "SQLITE_ERROR"},
                                });
                            }
                        };
                        values.push(Self::protocol_value(cell));
                    }
                    rows.push(Json::Array(values));
                }
                Ok(None) => break,
                Err(err) => {
                    return json!({
                        "type": "error",
                        "error": {"message": format!("{err}"), "code": "SQLITE_ERROR"},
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

impl PipelineTransport for SqlitePipelineTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let request: Json = serde_json::from_slice(body)
            .map_err(|err| TursoError::Protocol(format!("request json decode failed: {err}")))?;
        let items = request
            .get("requests")
            .and_then(Json::as_array)
            .ok_or_else(|| TursoError::Protocol("missing requests array".to_owned()))?;
        let db = self
            .db
            .lock()
            .map_err(|err| TursoError::Protocol(format!("db mutex poisoned: {err}")))?;

        let mut results = Vec::with_capacity(items.len());
        for item in items {
            match item.get("type").and_then(Json::as_str) {
                Some("execute") => {
                    let stmt = item.get("stmt").cloned().unwrap_or(Json::Null);
                    let sql = stmt.get("sql").and_then(Json::as_str).unwrap_or("");
                    let triggered = {
                        let mut fault_guard = self.boundary_fault.lock().map_err(|err| {
                            TursoError::Protocol(format!("fault mutex poisoned: {err}"))
                        })?;
                        if fault_guard
                            .as_ref()
                            .is_some_and(|fault| sql.starts_with(fault.sql_prefix))
                        {
                            fault_guard.take()
                        } else {
                            None
                        }
                    };
                    if let Some(fault) = triggered {
                        if fault.execute_first {
                            let _ = Self::execute_stmt(&db, &stmt);
                        }
                        return Err(TursoError::Protocol(
                            "injected transport boundary failure".to_owned(),
                        ));
                    }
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
                        "unexpected pipeline request type: {other:?}"
                    )));
                }
            }
        }

        serde_json::to_vec(&json!({"baton": "audit-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(format!("response json encode failed: {err}")))
    }
}

fn key_pool() -> [&'static str; 8] {
    [
        "alpha/1",
        "alpha/2",
        "alpha%wild_card",
        "beta*glob?key",
        "gamma'quote",
        "rec/v1/7431/s/00",
        "rec/v1/7431/p/00/0",
        "omega/unicode/\u{00e9}",
    ]
}

fn prefix_pool() -> [&'static str; 7] {
    [
        "", "alpha", "alpha/", "alpha%", "beta*", "rec/v1/", "missing/",
    ]
}

#[derive(Clone, Debug)]
enum ModelOp {
    PutMatching {
        key_idx: usize,
        payload: Vec<u8>,
    },
    PutStale {
        key_idx: usize,
        wrong_gen: Option<u64>,
        payload: Vec<u8>,
    },
    DeleteMatching {
        key_idx: usize,
    },
    DeleteStale {
        key_idx: usize,
        wrong_gen: u64,
    },
    Get {
        key_idx: usize,
    },
    Scan {
        prefix_idx: usize,
    },
    TxnCommit {
        first_idx: usize,
        second_idx: usize,
        a: Vec<u8>,
        b: Vec<u8>,
    },
    TxnAbort {
        key_idx: usize,
        payload: Vec<u8>,
    },
}

fn arb_model_op() -> impl Strategy<Value = ModelOp> {
    let payload_strat = prop::collection::vec(any::<u8>(), 0..24);
    prop_oneof![
        (0..8usize, payload_strat.clone())
            .prop_map(|(key_idx, payload)| ModelOp::PutMatching { key_idx, payload }),
        (0..8usize, prop::option::of(0..20u64), payload_strat.clone()).prop_map(
            |(key_idx, wrong_gen, payload)| ModelOp::PutStale {
                key_idx,
                wrong_gen,
                payload,
            }
        ),
        (0..8usize).prop_map(|key_idx| ModelOp::DeleteMatching { key_idx }),
        (0..8usize, 0..20u64)
            .prop_map(|(key_idx, wrong_gen)| ModelOp::DeleteStale { key_idx, wrong_gen }),
        (0..8usize).prop_map(|key_idx| ModelOp::Get { key_idx }),
        (0..7usize).prop_map(|prefix_idx| ModelOp::Scan { prefix_idx }),
        (
            0..8usize,
            0..8usize,
            payload_strat.clone(),
            payload_strat.clone()
        )
            .prop_map(|(first_idx, second_idx, a, b)| ModelOp::TxnCommit {
                first_idx,
                second_idx,
                a,
                b,
            }),
        (0..8usize, payload_strat)
            .prop_map(|(key_idx, payload)| ModelOp::TxnAbort { key_idx, payload }),
    ]
}

fn snapshot_key(tenant: &str, digest: &[u8; DIGEST_BYTES]) -> String {
    format!(
        "{SNAPSHOT_SPACE}{}/s/{}",
        hex::encode(tenant),
        hex::encode(digest)
    )
}

fn page_key(tenant: &str, digest: &[u8; DIGEST_BYTES], pos: u64) -> String {
    format!(
        "{SNAPSHOT_SPACE}{}/p/{}/{pos:020}",
        hex::encode(tenant),
        hex::encode(digest)
    )
}

fn hold_key(tenant: &str, digest: &[u8; DIGEST_BYTES]) -> String {
    format!(
        "{SNAPSHOT_SPACE}{}/h/{}",
        hex::encode(tenant),
        hex::encode(digest)
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_model_equivalence_with_memory_backend(
        ops in prop::collection::vec(arb_model_op(), 1..28),
    ) {
        let keys = key_pool();
        let prefixes = prefix_pool();
        let mut mem = MemoryBackend::new();
        let mut turso = TursoRecordBackend::open(SqlitePipelineTransport::in_memory()?)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        let mut last_generation = 0u64;

        for op in ops {
            match op {
                ModelOp::PutMatching { key_idx, payload } => {
                    let key = keys[key_idx];
                    let expected = mem
                        .get(key)
                        .map_err(|err| TestCaseError::fail(format!("mem get: {err}")))?
                        .map(|rec| rec.generation);
                    let mem_res = mem.put(key, expected, payload.clone());
                    let turso_res = turso.put(key, expected, payload);
                    prop_assert_eq!(&turso_res, &mem_res);
                    if let Ok(gen_val) = turso_res {
                        prop_assert!(gen_val > last_generation);
                        last_generation = gen_val;
                    }
                }
                ModelOp::PutStale { key_idx, wrong_gen, payload } => {
                    let key = keys[key_idx];
                    let mem_res = mem.put(key, wrong_gen, payload.clone());
                    let turso_res = turso.put(key, wrong_gen, payload);
                    prop_assert_eq!(&turso_res, &mem_res);
                    if let Ok(gen_val) = turso_res {
                        prop_assert!(gen_val > last_generation);
                        last_generation = gen_val;
                    }
                }
                ModelOp::DeleteMatching { key_idx } => {
                    let key = keys[key_idx];
                    let expected = mem
                        .get(key)
                        .map_err(|err| TestCaseError::fail(format!("mem get: {err}")))?
                        .map_or(0, |rec| rec.generation);
                    let mem_res = mem.delete(key, expected);
                    let turso_res = turso.delete(key, expected);
                    prop_assert_eq!(turso_res, mem_res);
                }
                ModelOp::DeleteStale { key_idx, wrong_gen } => {
                    let key = keys[key_idx];
                    let mem_res = mem.delete(key, wrong_gen);
                    let turso_res = turso.delete(key, wrong_gen);
                    prop_assert_eq!(turso_res, mem_res);
                }
                ModelOp::Get { key_idx } => {
                    let key = keys[key_idx];
                    let mem_res = mem.get(key);
                    let turso_res = turso.get(key);
                    prop_assert_eq!(turso_res, mem_res);
                }
                ModelOp::Scan { prefix_idx } => {
                    let prefix = prefixes[prefix_idx];
                    let mem_res = mem.scan(prefix);
                    let turso_res = turso.scan(prefix);
                    prop_assert_eq!(turso_res, mem_res);
                }
                ModelOp::TxnCommit { first_idx, second_idx, a, b } => {
                    let k1 = keys[first_idx];
                    let k2 = keys[second_idx];
                    let mem_res = mem.transaction(|backend| {
                        let exp1 = backend.get(k1)?.map(|rec| rec.generation);
                        let g1 = backend.put(k1, exp1, a.clone())?;
                        let exp2 = backend.get(k2)?.map(|rec| rec.generation);
                        let g2 = backend.put(k2, exp2, b.clone())?;
                        Ok((g1, g2))
                    });
                    let turso_res = turso.transaction(|backend| {
                        let exp1 = backend.get(k1)?.map(|rec| rec.generation);
                        let g1 = backend.put(k1, exp1, a.clone())?;
                        let exp2 = backend.get(k2)?.map(|rec| rec.generation);
                        let g2 = backend.put(k2, exp2, b.clone())?;
                        Ok((g1, g2))
                    });
                    prop_assert_eq!(&turso_res, &mem_res);
                    if let Ok((g1, g2)) = turso_res {
                        prop_assert!(g1 > last_generation);
                        prop_assert!(g2 > g1);
                        last_generation = g2;
                    }
                }
                ModelOp::TxnAbort { key_idx, payload } => {
                    let key = keys[key_idx];
                    let mem_res: Result<(), StoreError> = mem.transaction(|backend| {
                        let exp = backend.get(key)?.map(|rec| rec.generation);
                        let _ = backend.put(key, exp, payload.clone())?;
                        Err(StoreError::Conflict)
                    });
                    let turso_res: Result<(), StoreError> = turso.transaction(|backend| {
                        let exp = backend.get(key)?.map(|rec| rec.generation);
                        let _ = backend.put(key, exp, payload.clone())?;
                        Err(StoreError::Conflict)
                    });
                    prop_assert_eq!(turso_res, mem_res);
                }
            }
        }

        let final_mem = mem
            .scan("")
            .map_err(|err| TestCaseError::fail(format!("final mem scan: {err}")))?;
        let final_turso = turso
            .scan("")
            .map_err(|err| TestCaseError::fail(format!("final turso scan: {err}")))?;
        prop_assert_eq!(final_turso, final_mem);
    }

    #[test]
    fn prop_reopen_durability_preserves_records_and_counter(
        writes in prop::collection::vec(("[a-z0-9/_%-]{1,16}", prop::collection::vec(any::<u8>(), 0..32)), 1..15),
        post_reopen_bytes in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let db_path = dir.path().join("audit_reopen.sqlite");

        let (before_snapshot, max_gen) = {
            let mut backend = TursoRecordBackend::open(SqlitePipelineTransport::open_file(&db_path)?)
                .map_err(|err| TestCaseError::fail(format!("open 1: {err}")))?;
            let mut max_seen = 0u64;
            for (key, payload) in writes {
                let expected = backend
                    .get(&key)
                    .map_err(|err| TestCaseError::fail(format!("get: {err}")))?
                    .map(|rec| rec.generation);
                let g = backend
                    .put(&key, expected, payload)
                    .map_err(|err| TestCaseError::fail(format!("put: {err}")))?;
                prop_assert!(g > max_seen);
                max_seen = g;
            }
            let snapshot = backend
                .scan("")
                .map_err(|err| TestCaseError::fail(format!("scan 1: {err}")))?;
            (snapshot, max_seen)
        };

        let mut reopened = TursoRecordBackend::open(SqlitePipelineTransport::open_file(&db_path)?)
            .map_err(|err| TestCaseError::fail(format!("open 2: {err}")))?;
        let after_snapshot = reopened
            .scan("")
            .map_err(|err| TestCaseError::fail(format!("scan 2: {err}")))?;
        prop_assert_eq!(after_snapshot, before_snapshot);

        let next_gen = reopened
            .put("post/reopen/sentinel", None, post_reopen_bytes)
            .map_err(|err| TestCaseError::fail(format!("post reopen put: {err}")))?;
        prop_assert!(next_gen > max_gen);
    }

    #[test]
    fn prop_scan_prefix_lexical_order_and_punctuation(
        entries in prop::collection::vec(
            ("[a-z0-9/%_*?'-]{1,14}", prop::collection::vec(any::<u8>(), 0..16)),
            1..20,
        ),
        prefix in "[a-z0-9/%_*?'-]{0,5}",
    ) {
        let mut mem = MemoryBackend::new();
        let mut turso = TursoRecordBackend::open(SqlitePipelineTransport::in_memory()?)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;

        let mut dedup = BTreeMap::new();
        for (key, payload) in entries {
            dedup.insert(key, payload);
        }

        for (key, payload) in dedup {
            let g_mem = mem
                .put(&key, None, payload.clone())
                .map_err(|err| TestCaseError::fail(format!("mem put: {err}")))?;
            let g_turso = turso
                .put(&key, None, payload)
                .map_err(|err| TestCaseError::fail(format!("turso put: {err}")))?;
            prop_assert_eq!(g_turso, g_mem);
        }

        let mem_scan = mem
            .scan(&prefix)
            .map_err(|err| TestCaseError::fail(format!("mem scan: {err}")))?;
        let turso_scan = turso
            .scan(&prefix)
            .map_err(|err| TestCaseError::fail(format!("turso scan: {err}")))?;
        prop_assert_eq!(&turso_scan, &mem_scan);
        for pair in turso_scan.windows(2) {
            prop_assert!(pair[0].0 < pair[1].0);
        }
    }

    #[test]
    fn prop_remove_pages_isolates_tenant_and_digest(
        tenant_a in "[a-z0-9]{1,8}",
        tenant_b in "[a-z0-9]{1,8}",
        digest_a in prop::array::uniform32(any::<u8>()),
        digest_b in prop::array::uniform32(any::<u8>()),
        page_count in 1usize..6,
    ) {
        prop_assume!(tenant_a != tenant_b);
        prop_assume!(digest_a != digest_b);

        let mut mem = MemoryBackend::new();
        let mut turso = TursoRecordBackend::open(SqlitePipelineTransport::in_memory()?)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;

        let mut seed_keys = Vec::new();
        seed_keys.push(snapshot_key(&tenant_a, &digest_a));
        seed_keys.push(hold_key(&tenant_a, &digest_a));
        seed_keys.push(page_key(&tenant_a, &digest_b, 0));
        seed_keys.push(page_key(&tenant_b, &digest_a, 0));
        for pos in 0..page_count {
            let pos_u64 = u64::try_from(pos)
                .map_err(|err| TestCaseError::fail(format!("pos u64: {err}")))?;
            seed_keys.push(page_key(&tenant_a, &digest_a, pos_u64));
        }

        for key in &seed_keys {
            let _ = mem
                .put(key, None, vec![1, 2, 3])
                .map_err(|err| TestCaseError::fail(format!("mem put: {err}")))?;
            let _ = turso
                .put(key, None, vec![1, 2, 3])
                .map_err(|err| TestCaseError::fail(format!("turso put: {err}")))?;
        }

        let removed_mem = mem
            .remove_pages(&tenant_a, &digest_a)
            .map_err(|err| TestCaseError::fail(format!("mem remove_pages: {err}")))?;
        let removed_turso = turso
            .remove_pages(&tenant_a, &digest_a)
            .map_err(|err| TestCaseError::fail(format!("turso remove_pages: {err}")))?;
        prop_assert_eq!(removed_turso, page_count);
        prop_assert_eq!(removed_turso, removed_mem);

        let remaining_mem = mem
            .scan("")
            .map_err(|err| TestCaseError::fail(format!("mem scan: {err}")))?;
        let remaining_turso = turso
            .scan("")
            .map_err(|err| TestCaseError::fail(format!("turso scan: {err}")))?;
        prop_assert_eq!(remaining_turso, remaining_mem);
    }

    #[test]
    fn prop_retention_window_filters_and_paginates(
        tenant in "[a-z0-9]{1,8}",
        digests in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..8),
        include_malformed in any::<bool>(),
    ) {
        let mut mem = MemoryBackend::new();
        let mut turso = TursoRecordBackend::open(SqlitePipelineTransport::in_memory()?)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;

        let mut inserted = BTreeMap::new();
        for digest in digests {
            inserted.insert(snapshot_key(&tenant, &digest), vec![0xAA]);
            inserted.insert(page_key(&tenant, &digest, 0), vec![0xBB]);
        }
        if include_malformed {
            inserted.insert(format!("{SNAPSHOT_SPACE}malformed-no-slash"), vec![0xCC]);
        }

        for (key, payload) in inserted {
            let _ = mem
                .put(&key, None, payload.clone())
                .map_err(|err| TestCaseError::fail(format!("mem put: {err}")))?;
            let _ = turso
                .put(&key, None, payload)
                .map_err(|err| TestCaseError::fail(format!("turso put: {err}")))?;
        }

        let mut cursor: Option<String> = None;
        let mut collected_turso: Vec<(String, Versioned)> = Vec::new();
        loop {
            let page = turso
                .retention_window(SNAPSHOT_SPACE, cursor.as_deref())
                .map_err(|err| TestCaseError::fail(format!("turso retention_window: {err}")))?;
            if page.is_empty() {
                break;
            }
            for pair in page.windows(2) {
                prop_assert!(pair[0].0 < pair[1].0);
            }
            cursor = page.last().map(|(key, _)| key.clone());
            collected_turso.extend(page);
        }

        let mut cursor_mem: Option<String> = None;
        let mut collected_mem: Vec<(String, Versioned)> = Vec::new();
        loop {
            let page = mem
                .retention_window(SNAPSHOT_SPACE, cursor_mem.as_deref())
                .map_err(|err| TestCaseError::fail(format!("mem retention_window: {err}")))?;
            if page.is_empty() {
                break;
            }
            cursor_mem = page.last().map(|(key, _)| key.clone());
            collected_mem.extend(page);
        }

        // Turso filters out page records in SQL under SNAPSHOT_SPACE while preserving
        // parent snapshots and malformed keys without a second slash.
        let expected_filtered: Vec<(String, Versioned)> = collected_mem
            .into_iter()
            .filter(|(key, _)| {
                let tail = key.strip_prefix(SNAPSHOT_SPACE).unwrap_or("");
                !tail.contains('/') || key.contains("/s/")
            })
            .collect();
        prop_assert_eq!(collected_turso, expected_filtered);

        // Cursor outside prefix must fail with Corrupt("retention cursor").
        let bad_cursor = turso.retention_window(SNAPSHOT_SPACE, Some("other/key"));
        prop_assert_eq!(bad_cursor, Err(StoreError::Corrupt("retention cursor")));

        // Empty prefix has no prefix_successor and must fail with Corrupt("retention prefix").
        let bad_prefix = turso.retention_window("", None);
        prop_assert_eq!(bad_prefix, Err(StoreError::Corrupt("retention prefix")));
    }

    #[test]
    fn prop_delete_above_i64_max_returns_stale(
        offset in 1u64..10_000,
    ) {
        let mut turso = TursoRecordBackend::open(SqlitePipelineTransport::in_memory()?)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let gen_val = turso
            .put("bound/key", None, vec![9, 8, 7])
            .map_err(|err| TestCaseError::fail(format!("put: {err}")))?;
        prop_assert_eq!(gen_val, 1);

        let i64_max_u64 = u64::try_from(i64::MAX)
            .map_err(|err| TestCaseError::fail(format!("i64::MAX to u64: {err}")))?;
        let out_of_range = i64_max_u64.saturating_add(offset);
        let res = turso.delete("bound/key", out_of_range);
        prop_assert_eq!(res, Err(StoreError::Stale));

        let still_there = turso
            .get("bound/key")
            .map_err(|err| TestCaseError::fail(format!("get: {err}")))?;
        prop_assert_eq!(
            still_there,
            Some(Versioned {
                generation: 1,
                bytes: vec![9, 8, 7],
            })
        );
    }
}

#[test]
fn nested_transaction_rejected_without_corrupting_outer_txn() -> Result<(), TestCaseError> {
    let mut turso = TursoRecordBackend::open(SqlitePipelineTransport::in_memory()?)
        .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;

    let outer = turso.transaction(|backend| {
        let g1 = backend.put("outer/k1", None, vec![1])?;
        let nested = backend.transaction(|inner| inner.put("inner/k2", None, vec![2]));
        if nested != Err(StoreError::Unavailable) {
            return Err(StoreError::Corrupt("expected nested transaction rejection"));
        }
        let g2 = backend.put("outer/k3", None, vec![3])?;
        Ok((g1, g2))
    });

    prop_assert_eq!(outer, Ok((1, 2)));
    prop_assert_eq!(turso.get("inner/k2"), Ok(None),);
    prop_assert_eq!(
        turso.get("outer/k3"),
        Ok(Some(Versioned {
            generation: 2,
            bytes: vec![3],
        })),
    );
    Ok(())
}

#[test]
fn ambiguous_commit_poisons_connection_fail_closed_and_reopen_matches_durability()
-> Result<(), TestCaseError> {
    for execute_first in [false, true] {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let db_path = dir.path().join("poison_boundary.sqlite");
        let transport = SqlitePipelineTransport::open_file(&db_path)?;
        let mut turso = TursoRecordBackend::open(transport.clone())
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;

        transport.arm_fault("COMMIT", execute_first)?;
        let res = turso.transaction(|backend| backend.put("durable/key", None, vec![42]));
        prop_assert_eq!(res, Err(StoreError::Unavailable));

        // Poisoned backend must fail closed on every subsequent operation.
        let zero_digest = [0u8; DIGEST_BYTES];
        prop_assert_eq!(turso.get("durable/key"), Err(StoreError::Unavailable));
        prop_assert_eq!(
            turso.put("durable/key2", None, vec![1]),
            Err(StoreError::Unavailable)
        );
        prop_assert_eq!(turso.delete("durable/key", 1), Err(StoreError::Unavailable));
        prop_assert_eq!(
            turso.remove_pages("tenant", &zero_digest),
            Err(StoreError::Unavailable)
        );
        prop_assert_eq!(
            turso.retention_window(SNAPSHOT_SPACE, None),
            Err(StoreError::Unavailable)
        );
        prop_assert_eq!(turso.scan(""), Err(StoreError::Unavailable));
        prop_assert_eq!(
            turso.transaction(|backend| backend.get("durable/key")),
            Err(StoreError::Unavailable)
        );

        // Fresh reopen reflects actual durable SQLite outcome.
        let reopened = TursoRecordBackend::open(SqlitePipelineTransport::open_file(&db_path)?)
            .map_err(|err| TestCaseError::fail(format!("reopen: {err}")))?;
        let expected = if execute_first {
            Some(Versioned {
                generation: 1,
                bytes: vec![42],
            })
        } else {
            None
        };
        prop_assert_eq!(reopened.get("durable/key"), Ok(expected));
    }
    Ok(())
}
