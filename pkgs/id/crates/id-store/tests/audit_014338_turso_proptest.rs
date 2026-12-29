//! Property-based tests for `id_store::turso` `TenantStore` single/multi-table
//! model equivalence, prefix/range scans, transaction rollback/commit atomicity,
//! table kind guards, and transport token redaction
//! (Refs #30279, #25258, #22087, #16504, #9083, #9082, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use base64::Engine;
use id_store::turso::{HttpTransport, PipelineTransport, TableKind, TenantStore, TursoError};
use proptest::prelude::*;
use rusqlite::types::Value as SqliteValue;
use serde_json::{Value as Json, json};

#[derive(Clone, Debug)]
struct SqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
}

impl SqliteTransport {
    fn new() -> Self {
        Self {
            db: Arc::new(Mutex::new(rusqlite::Connection::open_in_memory().unwrap())),
        }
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

    fn execute(&self, db: &rusqlite::Connection, stmt: &Json) -> Json {
        let sql = stmt.get("sql").and_then(Json::as_str).unwrap_or("");
        let args: Vec<SqliteValue> = stmt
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
            .map(|idx| prepared.column_name(idx).unwrap_or("").to_owned())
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
            for idx in 0..column_count {
                values.push(Self::protocol_value(
                    row.get::<_, SqliteValue>(idx).unwrap(),
                ));
            }
            rows.push(Json::Array(values));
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
                    results.push(json!({"type": "ok", "response": {"type": "close"}}));
                }
                other => {
                    return Err(TursoError::Protocol(format!("unknown request {other:?}")));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "proptest-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

#[derive(Clone, Debug)]
enum SingleOp {
    Put(Vec<u8>, Vec<u8>),
    Remove(Vec<u8>),
}

fn arb_key() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(0u8..=8u8, 1..=6)
}

fn arb_val() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=32)
}

fn arb_single_op() -> impl Strategy<Value = SingleOp> {
    prop_oneof![
        (arb_key(), arb_val()).prop_map(|(k, v)| SingleOp::Put(k, v)),
        arb_key().prop_map(SingleOp::Remove),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn single_table_put_remove_and_prefix_scan_match_btree_model(
        ops in prop::collection::vec(arb_single_op(), 1..20),
        prefix in prop::collection::vec(0u8..=8u8, 0..=3),
    ) {
        let mut store = TenantStore::open(SqliteTransport::new()).expect("open tenant store");
        let mut model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();

        for op in ops {
            match op {
                SingleOp::Put(k, v) => {
                    store.put("events", &k, &v).expect("put");
                    model.insert(k, v);
                }
                SingleOp::Remove(k) => {
                    let removed = store.remove("events", &k).expect("remove");
                    let expected = model.remove(&k).is_some();
                    prop_assert_eq!(removed, expected);
                }
            }
        }

        for (k, v) in &model {
            prop_assert_eq!(store.get("events", k).expect("get"), Some(v.clone()));
        }

        let scanned = store.scan_prefix("events", &prefix, usize::MAX).expect("scan_prefix");
        let expected_scan: Vec<(Vec<u8>, Vec<u8>)> = model
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        prop_assert_eq!(scanned, expected_scan);
    }

    #[test]
    fn multi_table_put_dedup_and_remove_match_btreeset_model(
        writes in prop::collection::vec((arb_key(), arb_val()), 1..16),
        removals in prop::collection::vec((arb_key(), arb_val()), 0..8),
    ) {
        let mut store = TenantStore::open(SqliteTransport::new()).expect("open tenant store");
        let mut model: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> = BTreeMap::new();

        for (k, v) in &writes {
            store.multi_put("groups", k, v).expect("multi_put");
            // Second identical write must be idempotent.
            store.multi_put("groups", k, v).expect("multi_put dup");
            model.entry(k.clone()).or_default().insert(v.clone());
        }

        for (k, v) in &removals {
            let removed = store.multi_remove("groups", k, v).expect("multi_remove");
            let expected = model.get_mut(k).is_some_and(|set| set.remove(v));
            prop_assert_eq!(removed, expected);
        }

        for (k, set) in &model {
            let actual = store.multi_values("groups", k).expect("multi_values");
            let expected: Vec<Vec<u8>> = set.iter().cloned().collect();
            prop_assert_eq!(actual, expected);
        }
    }

    #[test]
    fn transaction_rollback_discards_and_commit_persists(
        k_roll in arb_key(),
        v_roll in arb_val(),
        k_comm in arb_key(),
        v_comm in arb_val(),
    ) {
        let mut store = TenantStore::open(SqliteTransport::new()).expect("open tenant store");

        // Rollback discards uncommitted writes.
        store.begin().expect("begin rollback tx");
        prop_assert!(store.connection().in_transaction());
        prop_assert!(matches!(store.begin(), Err(TursoError::Transaction(_))));
        store.put("events", &k_roll, &v_roll).expect("put inside tx");
        store.rollback().expect("rollback");
        prop_assert!(!store.connection().in_transaction());
        prop_assert_eq!(store.get("events", &k_roll).expect("get after rollback"), None);

        // Commit persists writes.
        store.begin().expect("begin commit tx");
        store.put("events", &k_comm, &v_comm).expect("put commit tx");
        store.commit().expect("commit");
        prop_assert_eq!(store.get("events", &k_comm).expect("get after commit"), Some(v_comm));
    }

    #[test]
    fn table_kind_guards_closed_connection_and_token_redaction(
        bad_table in "[a-z]{3,10}_not_a_table",
        token in "[A-Za-z0-9_-]{12,24}",
    ) {
        let mut store = TenantStore::open(SqliteTransport::new()).expect("open tenant store");

        prop_assert!(matches!(
            store.get(&bad_table, b"k"),
            Err(TursoError::UnknownTable(_))
        ));
        prop_assert!(matches!(
            store.put("groups", b"k", b"v"),
            Err(TursoError::WrongKind { wanted: TableKind::Single, actual: TableKind::Multi, .. })
        ), "expected WrongKind Single-over-Multi");
        prop_assert!(matches!(
            store.multi_put("events", b"k", b"v"),
            Err(TursoError::WrongKind { wanted: TableKind::Multi, actual: TableKind::Single, .. })
        ), "expected WrongKind Multi-over-Single");

        store.close().expect("close");
        prop_assert!(matches!(store.get("events", b"k"), Err(TursoError::Closed)));

        let http = HttpTransport::new("https://tenant.turso.example", token.clone())
            .expect("http transport");
        let rendered = format!("{http:?}");
        prop_assert!(!rendered.contains(&token));
    }
}
