//! Property-based equivalence, scope-isolation, CAS-conflict, and
//! crash/reopen persistence tests for `id_store::vfs_turso_store::TursoStore`
//! (Refs #14178, #14179, #18489, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tempfile::tempdir;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::{ScopeCursor, TombstoneKind};
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{
    FoldRecord, MemoryStore, ScopeStore, StoreError, publish, run, seal_scope,
};
use id_store::vfs_turso_store::TursoStore;

use vfs_fixture::{NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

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
enum Step {
    Snapshot {
        items: Vec<(usize, usize, u64, bool)>,
    },
    Tombstone {
        slot: usize,
        stale: bool,
    },
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![
        proptest::collection::vec(
            (
                0usize..10,
                0usize..3,
                1_700_000_000_000u64..1_700_000_050_000u64,
                any::<bool>()
            ),
            1..=4,
        )
        .prop_map(|items| Step::Snapshot { items }),
        (0usize..10, any::<bool>()).prop_map(|(slot, stale)| Step::Tombstone { slot, stale }),
    ]
}

fn build_records(steps: &[Step]) -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let mut records = Vec::with_capacity(steps.len());
    for step in steps {
        match step {
            Step::Snapshot { items } => {
                // Keep each snapshot's (content, locator) pairs deduplicated by slot.
                let mut seen = BTreeMap::new();
                for &(slot, class, observed_at, with_object) in items {
                    seen.entry(slot)
                        .or_insert_with(|| located(slot, class, observed_at, with_object));
                }
                let entries: Vec<_> = seen.into_values().collect();
                records.push(producer.snapshot(&entries));
            }
            Step::Tombstone { slot, stale } => {
                let kind = if *stale {
                    TombstoneKind::Stale
                } else {
                    TombstoneKind::Delete
                };
                let target = located(*slot, 0, 1_700_000_000_000, false);
                // `Producer::tombstone` is a tombstone against the
                // current head: it computes `next_generation - 1`,
                // which requires a prior snapshot (every production
                // fixture use snapshots first). A tombstone step that
                // arrives before any snapshot therefore first issues
                // a snapshot asserting the target.
                if producer.head.is_none() {
                    records.push(producer.snapshot(std::slice::from_ref(&target)));
                }
                records.push(producer.tombstone(kind, &target));
            }
        }
    }
    records
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn turso_store_round_trips_and_matches_memory_store(
        steps in proptest::collection::vec(step_strategy(), 1..=6),
        chunk in 1usize..=4,
        do_seal in any::<bool>(),
    ) {
        let records = build_records(&steps);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("vfs_equiv.sqlite");

        let mut mem_bucket = BTreeMap::new();
        let mut turso_bucket = BTreeMap::new();
        let layout = Layout::new(NAMESPACE, TENANT);
        for record in &records {
            publish(&mut mem_bucket, &layout, record).unwrap();
            publish(&mut turso_bucket, &layout, record).unwrap();
        }

        let mut mem = MemoryStore::new();
        run(&mut mem, NAMESPACE, TENANT, &records, chunk, &dispatch()).unwrap();

        let mut turso = TursoStore::open(SqliteTransport::open(&db_path), NAMESPACE, TENANT).unwrap();
        prop_assert_eq!(turso.scope(), (NAMESPACE, TENANT));
        prop_assert!(turso.load().is_none());
        run(&mut turso, NAMESPACE, TENANT, &records, chunk, &dispatch()).unwrap();

        if do_seal {
            let mem_sealed = seal_scope(&mut mem, &mut mem_bucket, SIGNER, &key()).unwrap();
            let turso_sealed = seal_scope(&mut turso, &mut turso_bucket, SIGNER, &key()).unwrap();
            prop_assert_eq!(turso_sealed.is_some(), mem_sealed.is_some());
        }

        // Drop and reopen on the same SQLite database to verify full persistence.
        drop(turso);
        let reopened = TursoStore::open(SqliteTransport::open(&db_path), NAMESPACE, TENANT).unwrap();
        prop_assert_eq!(reopened.load(), mem.load());
    }

    #[test]
    fn crash_reopen_between_each_record_converges_to_unbroken_run(
        steps in proptest::collection::vec(step_strategy(), 1..=5),
    ) {
        let records = build_records(&steps);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("vfs_crash.sqlite");

        let mut mem = MemoryStore::new();
        run(&mut mem, NAMESPACE, TENANT, &records, 1, &dispatch()).unwrap();

        for record in &records {
            let mut store =
                TursoStore::open(SqliteTransport::open(&db_path), NAMESPACE, TENANT).unwrap();
            run(&mut store, NAMESPACE, TENANT, std::slice::from_ref(record), 1, &dispatch()).unwrap();
        }

        let reopened = TursoStore::open(SqliteTransport::open(&db_path), NAMESPACE, TENANT).unwrap();
        prop_assert_eq!(reopened.load(), mem.load());
    }

    #[test]
    fn cas_conflict_and_scope_mismatch_preserve_committed_state(
        steps in proptest::collection::vec(step_strategy(), 1..=3),
        other_tenant in "[a-z][a-z0-9:-]{2,12}",
    ) {
        prop_assume!(other_tenant != TENANT);
        let records = build_records(&steps);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("vfs_cas.sqlite");

        let mut store = TursoStore::open(SqliteTransport::open(&db_path), NAMESPACE, TENANT).unwrap();
        run(&mut store, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();
        let committed = store.load().unwrap();

        // Wrong expected cursor must return StoreError::Conflict without mutating state.
        let stale_cursor = ScopeCursor {
            head_generation: Some(999_999),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert_eq!(
            store.commit(Some(&stale_cursor), &committed),
            Err(StoreError::Conflict)
        );
        prop_assert_eq!(store.commit(None, &committed), Err(StoreError::Conflict));
        let loaded = store.load();
        prop_assert_eq!(loaded.as_ref(), Some(&committed));

        // A store bound to a different tenant_scope must reject committing `committed`
        // and must observe an isolated empty scope on the same database file.
        let mut other =
            TursoStore::open(SqliteTransport::open(&db_path), NAMESPACE, &other_tenant).unwrap();
        prop_assert!(other.load().is_none());
        prop_assert_eq!(
            other.commit(None, &committed),
            Err(StoreError::Unavailable)
        );
        prop_assert!(other.load().is_none());
        let loaded = store.load();
        prop_assert_eq!(loaded.as_ref(), Some(&committed));
    }
}
