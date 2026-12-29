//! Property-based tests for `TursoRecordBackend` covering `remove_pages`
//! tenant/digest isolation, `retention_window` pagination and cursor
//! validation, panic-unwind rollback, nested transaction rejection, and
//! poisoned-session fail-closed semantics (Refs #9140, #18781, #25959, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tempfile::tempdir;

use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError};
use id_store::recommendation_turso_store::TursoRecordBackend;
use id_store::turso::{PipelineTransport, TursoError};

const SNAPSHOT_PREFIX: &str = "rec/v1/";

fn page_key(tenant: &str, digest: &[u8; 32], position: u64) -> String {
    format!(
        "{SNAPSHOT_PREFIX}{}/p/{}/{position:020}",
        hex::encode(tenant),
        hex::encode(digest)
    )
}

fn snapshot_key(tenant: &str, digest: &[u8; 32]) -> String {
    format!(
        "{SNAPSHOT_PREFIX}{}/s/{}",
        hex::encode(tenant),
        hex::encode(digest)
    )
}

#[derive(Clone, Debug)]
struct FaultableSqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
    fail_commit: Arc<AtomicBool>,
}

impl FaultableSqliteTransport {
    fn open(path: &Path) -> Self {
        Self {
            db: Arc::new(Mutex::new(rusqlite::Connection::open(path).unwrap())),
            fail_commit: Arc::new(AtomicBool::new(false)),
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
        if self.fail_commit.load(Ordering::SeqCst) && sql.trim().eq_ignore_ascii_case("COMMIT") {
            return json!({
                "type": "error",
                "error": {"message": "injected commit failure", "code": "SQLITE_IOERR"},
            });
        }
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

impl PipelineTransport for FaultableSqliteTransport {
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

fn tenant_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("tenant-a".to_owned()),
        Just("tenant-b".to_owned()),
        "[a-z0-9_-]{1,12}",
    ]
}

fn digest_strategy() -> impl Strategy<Value = [u8; 32]> {
    any::<u8>().prop_map(|b| [b; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn remove_pages_isolates_tenant_and_digest_matching_memory_backend(
        t_a in tenant_strategy(),
        t_b in tenant_strategy(),
        d_a in digest_strategy(),
        d_b in digest_strategy(),
        pages_a in proptest::collection::btree_set(0u64..8, 1..=5),
        pages_b in proptest::collection::btree_set(0u64..8, 1..=5),
        payload in proptest::collection::vec(any::<u8>(), 0..=24),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec_pages.sqlite");
        let mut turso =
            TursoRecordBackend::open(FaultableSqliteTransport::open(&db_path)).unwrap();
        let mut mem = MemoryBackend::default();

        // Populate parent snapshots and page keys for both (t_a, d_a) and (t_b, d_b).
        for (tenant, digest, pages) in [(&t_a, &d_a, &pages_a), (&t_b, &d_b, &pages_b)] {
            let skey = snapshot_key(tenant, digest);
            let exp_m = mem.get(&skey).unwrap().map(|v| v.generation);
            let exp_t = turso.get(&skey).unwrap().map(|v| v.generation);
            prop_assert_eq!(exp_t, exp_m);
            prop_assert_eq!(
                turso.put(&skey, exp_t, payload.clone()),
                mem.put(&skey, exp_m, payload.clone())
            );
            for &pos in pages {
                let pkey = page_key(tenant, digest, pos);
                let em = mem.get(&pkey).unwrap().map(|v| v.generation);
                let et = turso.get(&pkey).unwrap().map(|v| v.generation);
                prop_assert_eq!(et, em);
                prop_assert_eq!(
                    turso.put(&pkey, et, payload.clone()),
                    mem.put(&pkey, em, payload.clone())
                );
            }
        }

        let removed_mem = mem.remove_pages(&t_a, &d_a);
        let removed_turso = turso.remove_pages(&t_a, &d_a);
        prop_assert_eq!(removed_turso, removed_mem);
        prop_assert_eq!(turso.scan(""), mem.scan(""));

        // Reopen and confirm durability of the deletion.
        drop(turso);
        let reopened =
            TursoRecordBackend::open(FaultableSqliteTransport::open(&db_path)).unwrap();
        prop_assert_eq!(reopened.scan(""), mem.scan(""));
    }

    #[test]
    fn retention_window_matches_memory_backend_and_rejects_out_of_prefix_cursor(
        tenants in proptest::collection::vec(tenant_strategy(), 1..=3),
        digests in proptest::collection::vec(digest_strategy(), 1..=3),
        payload in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec_ret.sqlite");
        let mut turso =
            TursoRecordBackend::open(FaultableSqliteTransport::open(&db_path)).unwrap();
        let mut mem = MemoryBackend::default();

        for tenant in &tenants {
            for digest in &digests {
                for key in [snapshot_key(tenant, digest), page_key(tenant, digest, 0)] {
                    let em = mem.get(&key).unwrap().map(|v| v.generation);
                    let et = turso.get(&key).unwrap().map(|v| v.generation);
                    prop_assert_eq!(
                        turso.put(&key, et, payload.clone()),
                        mem.put(&key, em, payload.clone())
                    );
                }
            }
        }

        // Snapshot retention_window excludes page keys (`p/`) and keeps parent snapshots (`s/`).
        let win_mem = mem.retention_window(SNAPSHOT_PREFIX, None).unwrap();
        let win_turso = turso.retention_window(SNAPSHOT_PREFIX, None).unwrap();
        prop_assert_eq!(&win_turso, &win_mem);

        if let Some((first_key, _)) = win_turso.first() {
            let next_mem = mem.retention_window(SNAPSHOT_PREFIX, Some(first_key)).unwrap();
            let next_turso = turso.retention_window(SNAPSHOT_PREFIX, Some(first_key)).unwrap();
            prop_assert_eq!(next_turso, next_mem);
        }

        // Out-of-prefix `after` cursor must fail with StoreError::Corrupt.
        prop_assert!(matches!(
            turso.retention_window(SNAPSHOT_PREFIX, Some("unrelated/key")),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn panic_inside_transaction_rolls_back_and_nested_tx_is_rejected(
        base_key in "rec/v1/base/[a-z0-9]{1,8}",
        base_val in proptest::collection::vec(any::<u8>(), 0..=24),
        temp_key in "rec/v1/temp/[a-z0-9]{1,8}",
        temp_val in proptest::collection::vec(any::<u8>(), 0..=24),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec_tx.sqlite");
        let mut turso =
            TursoRecordBackend::open(FaultableSqliteTransport::open(&db_path)).unwrap();

        turso.put(&base_key, None, base_val).unwrap();
        let before = turso.scan("").unwrap();

        // Nested transaction must return StoreError::Unavailable without corrupting outer tx.
        let nested_res = turso.transaction(|backend| {
            let inner = backend.transaction(|_| Ok(()));
            if !matches!(inner, Err(StoreError::Unavailable)) {
                return Err(StoreError::Corrupt("nested transaction unexpectedly succeeded"));
            }
            Ok(())
        });
        prop_assert_eq!(nested_res, Ok(()));
        prop_assert_eq!(turso.scan("").unwrap(), before.clone());

        // Panic inside transaction must roll back uncommitted mutations.
        let panic_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = turso.transaction(|backend| -> Result<(), StoreError> {
                backend.put(&temp_key, None, temp_val.clone())?;
                panic!("simulated callback panic");
            });
        }));
        prop_assert!(panic_res.is_err());
        prop_assert_eq!(turso.scan("").unwrap(), before.clone());

        drop(turso);
        let reopened =
            TursoRecordBackend::open(FaultableSqliteTransport::open(&db_path)).unwrap();
        prop_assert_eq!(reopened.scan("").unwrap(), before);
    }

    #[test]
    fn commit_failure_poisons_session_and_fails_closed(
        key in "rec/v1/poison/[a-z0-9]{1,8}",
        val in proptest::collection::vec(any::<u8>(), 0..=24),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("rec_poison.sqlite");
        let transport = FaultableSqliteTransport::open(&db_path);
        let fail_flag = Arc::clone(&transport.fail_commit);
        let mut turso = TursoRecordBackend::open(transport).unwrap();

        fail_flag.store(true, Ordering::SeqCst);
        let err = turso.put(&key, None, val.clone());
        prop_assert_eq!(err, Err(StoreError::Unavailable));

        // Even after clearing the transport fault, the poisoned backend must fail closed.
        fail_flag.store(false, Ordering::SeqCst);
        prop_assert_eq!(turso.get(&key), Err(StoreError::Unavailable));
        prop_assert_eq!(turso.scan(""), Err(StoreError::Unavailable));
        prop_assert_eq!(
            turso.retention_window(SNAPSHOT_PREFIX, None),
            Err(StoreError::Unavailable)
        );
        prop_assert_eq!(turso.put(&key, None, val), Err(StoreError::Unavailable));
        prop_assert_eq!(turso.delete(&key, 1), Err(StoreError::Unavailable));
        prop_assert_eq!(turso.transaction(|_| Ok(())), Err(StoreError::Unavailable));
    }
}
