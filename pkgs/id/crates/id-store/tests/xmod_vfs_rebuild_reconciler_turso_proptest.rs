//! Cross-module property-based integration tests spanning `vfs_rebuild`,
//! `vfs_reconciler`, and `vfs_turso_store` (#4405).
//!
//! Invariants verified:
//! 1. Reconciling randomized snapshot/tombstone streams into a SQLite-backed
//!    `TursoStore` matches the in-memory `MemoryStore` oracle across report
//!    totals, committed rows, cursor, outbox, `AuditOutcome::Match`, and
//!    independent `vfs_rebuild::rebuild` output.
//! 2. Dropping and reopening `TursoStore` across incremental reconcile passes
//!    converges to the exact same state and rebuilt projection as an unbroken
//!    single-pass `MemoryStore` run.
//! 3. Multi-generation sealing via `reconcile` allows `vfs_rebuild::rebuild`
//!    to time-travel to every historical sealed `EpochKey` and reproduce the
//!    exact row set recorded at that epoch.
//! 4. Single-writer CAS conflict (`StoreError::Conflict`) leaves committed
//!    state intact, and two tenant scopes sharing one SQLite database remain
//!    strictly isolated.
//! 5. Reconcile replay is idempotent, and deleting a sealed record from the
//!    bucket triggers `AuditOutcome::Divergence` in `vfs_reconciler` and
//!    `RebuildError::MissingRecord` in `vfs_rebuild`.
//! 6. An empty bucket fails closed with `AuditOutcome::NoSealedManifest` in
//!    `vfs_reconciler` and `RebuildError::NoManifest` in `vfs_rebuild`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tempfile::NamedTempFile;

use id_core::hash_profile::ProfileDispatch;

use id_store::location_index::TombstoneKind;
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_manifest::{EpochKey, Layout};
use id_store::vfs_projector::{
    FoldRecord, MemoryStore, ScopeState, ScopeStore, StoreError, publish,
};
use id_store::vfs_rebuild::{RebuildError, rebuild};
use id_store::vfs_reconciler::{AuditOutcome, ReconcileConfig, reconcile};
use id_store::vfs_rows::VfsRow;
use id_store::vfs_turso_store::TursoStore;

use vfs_fixture::{Located, NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

/// In-process Turso pipeline transport backed by a real SQLite file.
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
                        "test endpoint met unknown request {other:?}"
                    )));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "test-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

fn open_turso(path: &Path, tenant_scope: &str) -> TursoStore<SqliteTransport> {
    TursoStore::open(SqliteTransport::open(path), NAMESPACE, tenant_scope).unwrap()
}

/// Strategy for a single location assertion in a generated snapshot.
#[derive(Debug, Clone)]
struct LocSpec {
    slot: usize,
    class: usize,
    observed_delta: u64,
    with_object: bool,
}

/// Strategy for a tombstone following a snapshot.
#[derive(Debug, Clone)]
struct TombSpec {
    slot: usize,
    is_stale: bool,
}

/// One generated generation step: a snapshot followed by zero or more tombstones.
#[derive(Debug, Clone)]
struct GenStep {
    locs: Vec<LocSpec>,
    tombs: Vec<TombSpec>,
}

fn arb_loc_spec() -> impl Strategy<Value = LocSpec> {
    (0usize..10, 0usize..3, 0u64..500, any::<bool>()).prop_map(
        |(slot, class, observed_delta, with_object)| LocSpec {
            slot,
            class,
            observed_delta,
            with_object,
        },
    )
}

fn arb_tomb_spec() -> impl Strategy<Value = TombSpec> {
    (0usize..10, any::<bool>()).prop_map(|(slot, is_stale)| TombSpec { slot, is_stale })
}

fn arb_gen_step() -> impl Strategy<Value = GenStep> {
    (
        prop::collection::vec(arb_loc_spec(), 1..=5),
        prop::collection::vec(arb_tomb_spec(), 0..=2),
    )
        .prop_map(|(locs, tombs)| GenStep { locs, tombs })
}

fn build_records_from_steps(producer: &mut Producer, steps: &[GenStep]) -> Vec<FoldRecord> {
    let mut records = Vec::new();
    let mut base_time = 1_700_000_000_000u64 + producer.next_generation * 10_000;
    for step in steps {
        let assertions: Vec<Located> = step
            .locs
            .iter()
            .enumerate()
            .map(|(idx, spec)| {
                let ts = base_time + spec.observed_delta + u64::try_from(idx).unwrap_or(0);
                located(spec.slot, spec.class, ts, spec.with_object)
            })
            .collect();
        records.push(producer.snapshot(&assertions));
        for tomb in &step.tombs {
            let target = located(tomb.slot, 0, base_time + 1_000, false);
            let kind = if tomb.is_stale {
                TombstoneKind::Stale
            } else {
                TombstoneKind::Delete
            };
            records.push(producer.tombstone(kind, &target));
        }
        base_time += 10_000;
    }
    records
}

fn publish_all(bucket: &mut BTreeMap<String, Vec<u8>>, records: &[FoldRecord]) {
    let layout = Layout::new(NAMESPACE, TENANT);
    for record in records {
        publish(bucket, &layout, record).unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_reconcile_turso_matches_memory_and_rebuilds_identically(
        steps in prop::collection::vec(arb_gen_step(), 1..=3),
        threshold_offset in 0usize..4,
    ) {
        let mut producer = Producer::new();
        let records = build_records_from_steps(&mut producer, &steps);
        let seal_threshold = 1 + (threshold_offset % records.len());

        let mut mem_bucket = BTreeMap::new();
        let mut turso_bucket = BTreeMap::new();
        publish_all(&mut mem_bucket, &records);
        publish_all(&mut turso_bucket, &records);

        let mut mem_store = MemoryStore::new();
        let db_file = NamedTempFile::new().unwrap();
        let mut turso_store = open_turso(db_file.path(), TENANT);

        let cfg = ReconcileConfig { seal_threshold };
        let mem_report = reconcile(
            &mut mem_store,
            &mut mem_bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        let turso_report = reconcile(
            &mut turso_store,
            &mut turso_bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();

        prop_assert_eq!(turso_report.snapshots_folded, mem_report.snapshots_folded);
        prop_assert_eq!(turso_report.tombstones_folded, mem_report.tombstones_folded);
        prop_assert_eq!(turso_report.signals, mem_report.signals);
        prop_assert_eq!(turso_report.behind_cursor, mem_report.behind_cursor);
        prop_assert_eq!(turso_report.sealed, mem_report.sealed);
        let expected_seal =
            turso_report.snapshots_folded + turso_report.tombstones_folded >= seal_threshold;
        prop_assert_eq!(turso_report.sealed.is_some(), expected_seal);
        let expected_audit = if expected_seal {
            AuditOutcome::Match
        } else {
            AuditOutcome::NoSealedManifest
        };
        prop_assert_eq!(&turso_report.audit, &expected_audit);
        prop_assert_eq!(&mem_report.audit, &expected_audit);

        let mem_state = mem_store.load().unwrap();
        let turso_state = turso_store.load().unwrap();
        prop_assert_eq!(turso_state.rows(), mem_state.rows());
        prop_assert_eq!(turso_state.cursor(), mem_state.cursor());
        prop_assert_eq!(turso_state.epoch(), mem_state.epoch());
        prop_assert_eq!(turso_state.outbox(), mem_state.outbox());
        prop_assert_eq!(turso_state.unsealed(), mem_state.unsealed());

        if expected_seal {
            let rebuilt = rebuild(&turso_bucket, NAMESPACE, TENANT, None, &dispatch()).unwrap();
            prop_assert_eq!(rebuilt.rows, turso_state.rows());
            prop_assert_eq!(rebuilt.projection.rows, turso_state.rows().len());
            prop_assert_eq!(Some(rebuilt.cursor.epoch()), turso_state.epoch());
        } else {
            let err = rebuild(&turso_bucket, NAMESPACE, TENANT, None, &dispatch());
            let is_no_manifest = matches!(err, Err(RebuildError::NoManifest));
            prop_assert!(is_no_manifest);
        }
    }

    #[test]
    fn prop_turso_drop_reopen_between_incremental_reconcile_passes(
        batch_one in prop::collection::vec(arb_gen_step(), 1..=2),
        batch_two in prop::collection::vec(arb_gen_step(), 1..=2),
    ) {
        let mut producer = Producer::new();
        let recs_one = build_records_from_steps(&mut producer, &batch_one);
        let recs_two = build_records_from_steps(&mut producer, &batch_two);

        let mut turso_bucket = BTreeMap::new();
        let db_file = NamedTempFile::new().unwrap();
        let cfg = ReconcileConfig { seal_threshold: 1 };

        // Pass 1 on initial TursoStore instance.
        publish_all(&mut turso_bucket, &recs_one);
        {
            let mut store = open_turso(db_file.path(), TENANT);
            let r1 = reconcile(
                &mut store,
                &mut turso_bucket,
                NAMESPACE,
                TENANT,
                cfg,
                &dispatch(),
                SIGNER,
                &key(),
            )
            .unwrap();
            prop_assert_eq!(r1.audit, AuditOutcome::Match);
            prop_assert!(r1.sealed.is_some());
        }

        // Drop and reopen TursoStore on the same SQLite file for pass 2.
        publish_all(&mut turso_bucket, &recs_two);
        let turso_state = {
            let mut reopened = open_turso(db_file.path(), TENANT);
            let r2 = reconcile(
                &mut reopened,
                &mut turso_bucket,
                NAMESPACE,
                TENANT,
                cfg,
                &dispatch(),
                SIGNER,
                &key(),
            )
            .unwrap();
            prop_assert_eq!(r2.audit, AuditOutcome::Match);
            prop_assert!(r2.sealed.is_some());
            reopened.load().unwrap()
        };

        // Reference two-pass MemoryStore matching the exact pass boundaries.
        let mut mem_bucket = BTreeMap::new();
        let mut mem_store = MemoryStore::new();
        publish_all(&mut mem_bucket, &recs_one);
        let r1_mem = reconcile(
            &mut mem_store,
            &mut mem_bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(r1_mem.audit, AuditOutcome::Match);
        prop_assert!(r1_mem.sealed.is_some());
        publish_all(&mut mem_bucket, &recs_two);
        let r2_mem = reconcile(
            &mut mem_store,
            &mut mem_bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(r2_mem.audit, AuditOutcome::Match);
        prop_assert!(r2_mem.sealed.is_some());
        let mem_state = mem_store.load().unwrap();

        prop_assert_eq!(turso_state.rows(), mem_state.rows());
        prop_assert_eq!(turso_state.epoch(), mem_state.epoch());

        let rebuilt = rebuild(&turso_bucket, NAMESPACE, TENANT, None, &dispatch()).unwrap();
        prop_assert_eq!(rebuilt.rows, mem_state.rows());
        prop_assert_eq!(rebuilt.chain.len(), 2);

        // One pass that catches up on both batches ends in the same place (#29406).
        let mut once_bucket = BTreeMap::new();
        let mut once_store = MemoryStore::new();
        publish_all(&mut once_bucket, &recs_one);
        publish_all(&mut once_bucket, &recs_two);
        let once = reconcile(
            &mut once_store,
            &mut once_bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert!(once.behind_cursor.is_empty());
        prop_assert_eq!(once_store.load().unwrap().rows(), mem_state.rows());
    }

    #[test]
    fn prop_multi_generation_rebuild_time_travel_matches_each_sealed_epoch(
        batches in prop::collection::vec(prop::collection::vec(arb_gen_step(), 1..=1), 2..=3),
    ) {
        let mut producer = Producer::new();
        let mut bucket = BTreeMap::new();
        let db_file = NamedTempFile::new().unwrap();
        let mut store = open_turso(db_file.path(), TENANT);
        let cfg = ReconcileConfig { seal_threshold: 1 };

        let mut sealed_history: Vec<(EpochKey, Vec<VfsRow>)> = Vec::new();
        for batch in &batches {
            let recs = build_records_from_steps(&mut producer, batch);
            publish_all(&mut bucket, &recs);
            let report = reconcile(
                &mut store,
                &mut bucket,
                NAMESPACE,
                TENANT,
                cfg,
                &dispatch(),
                SIGNER,
                &key(),
            )
            .unwrap();
            let epoch = report.sealed.unwrap();
            prop_assert_eq!(report.audit, AuditOutcome::Match);
            let rows = store.load().unwrap().rows();
            sealed_history.push((epoch, rows));
        }

        for (idx, (epoch, expected_rows)) in sealed_history.iter().enumerate() {
            let pinned = rebuild(&bucket, NAMESPACE, TENANT, Some(*epoch), &dispatch()).unwrap();
            prop_assert_eq!(&pinned.rows, expected_rows);
            prop_assert_eq!(pinned.chain.len(), idx + 1);
            prop_assert_eq!(pinned.cursor.epoch(), *epoch);
        }

        let head = rebuild(&bucket, NAMESPACE, TENANT, None, &dispatch()).unwrap();
        let (last_epoch, last_rows) = sealed_history.last().unwrap();
        prop_assert_eq!(head.cursor.epoch(), *last_epoch);
        prop_assert_eq!(&head.rows, last_rows);
    }

    #[test]
    fn prop_turso_cas_conflict_preserves_state_and_dual_scopes_stay_isolated(
        steps in prop::collection::vec(arb_gen_step(), 1..=2),
    ) {
        let mut producer = Producer::new();
        let records = build_records_from_steps(&mut producer, &steps);
        let mut bucket = BTreeMap::new();
        publish_all(&mut bucket, &records);

        let db_file = NamedTempFile::new().unwrap();
        let mut writer_a = open_turso(db_file.path(), TENANT);
        let mut writer_b = open_turso(db_file.path(), TENANT);
        let other_scope = "tenant:atlas-isolated";
        let mut isolated_store = open_turso(db_file.path(), other_scope);

        // Writer A reconciles and commits.
        let report = reconcile(
            &mut writer_a,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 1 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(report.audit, AuditOutcome::Match);
        let committed = writer_a.load().unwrap();

        // Rival writer B attempts a stale CAS commit with expected = None.
        let stale_state = ScopeState::new(NAMESPACE, TENANT).unwrap();
        let conflict = writer_b.commit(None, &stale_state);
        prop_assert_eq!(conflict, Err(StoreError::Conflict));

        // Committed state for TENANT must remain intact.
        let after_conflict = writer_a.load().unwrap();
        prop_assert_eq!(after_conflict.rows(), committed.rows());
        prop_assert_eq!(after_conflict.cursor(), committed.cursor());

        // Second scope sharing the same SQLite DB must still be empty and isolated.
        prop_assert!(isolated_store.load().is_none());
        let empty_other = ScopeState::new(NAMESPACE, other_scope).unwrap();
        isolated_store.commit(None, &empty_other).unwrap();
        prop_assert!(isolated_store.load().is_some());
        prop_assert!(isolated_store.load().unwrap().rows().is_empty());

        // TENANT remains unaffected by commits to other_scope.
        let still_committed = writer_a.load().unwrap();
        prop_assert_eq!(still_committed.rows(), committed.rows());
        prop_assert_eq!(still_committed.outbox(), committed.outbox());
    }

    #[test]
    fn prop_reconcile_idempotent_on_replay_and_detects_bucket_tampering(
        steps in prop::collection::vec(arb_gen_step(), 1..=2),
    ) {
        let mut producer = Producer::new();
        let records = build_records_from_steps(&mut producer, &steps);
        let mut bucket = BTreeMap::new();
        publish_all(&mut bucket, &records);

        let db_file = NamedTempFile::new().unwrap();
        let mut store = open_turso(db_file.path(), TENANT);
        let cfg = ReconcileConfig { seal_threshold: 1 };

        let first = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(first.audit, AuditOutcome::Match);
        let snapshot_rows = store.load().unwrap().rows();

        // Replay must be a clean no-op with matching audit.
        let replay = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(replay.snapshots_folded, 0);
        prop_assert_eq!(replay.tombstones_folded, 0);
        prop_assert_eq!(replay.signals, 0);
        prop_assert_eq!(replay.sealed, None);
        prop_assert_eq!(replay.audit, AuditOutcome::Match);
        prop_assert_eq!(store.load().unwrap().rows(), snapshot_rows);

        // Tamper with the bucket by deleting the last sealed record object.
        let layout = Layout::new(NAMESPACE, TENANT);
        let target_key = records.last().unwrap().manifest_record(&layout).unwrap().key;
        let removed = bucket.remove(&target_key);
        prop_assert!(removed.is_some());

        let tampered = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        let is_div = matches!(tampered.audit, AuditOutcome::Divergence { .. });
        prop_assert!(is_div);

        let rebuild_err = rebuild(&bucket, NAMESPACE, TENANT, None, &dispatch()).unwrap_err();
        prop_assert_eq!(rebuild_err, RebuildError::MissingRecord { key: target_key });
    }

    #[test]
    fn prop_empty_bucket_fail_closed_for_reconcile_and_rebuild(
        seal_threshold in 1usize..=64,
    ) {
        let mut bucket = BTreeMap::new();
        let db_file = NamedTempFile::new().unwrap();
        let mut store = open_turso(db_file.path(), TENANT);

        let report = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(report.snapshots_folded, 0);
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert_eq!(report.signals, 0);
        prop_assert!(report.behind_cursor.is_empty());
        prop_assert_eq!(report.sealed, None);
        prop_assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
        prop_assert!(store.load().is_none());

        let err = rebuild(&bucket, NAMESPACE, TENANT, None, &dispatch()).unwrap_err();
        prop_assert_eq!(err, RebuildError::NoManifest);
    }
}
