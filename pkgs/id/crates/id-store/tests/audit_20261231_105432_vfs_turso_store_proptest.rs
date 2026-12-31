//! Property-based audit tests for `id_store::vfs_turso_store` (Pass 5 Batch 9).
//!
//! Covers H2 (#14178), H3 (#14179), and serving-store slice (#18489):
//! - Lossless `ScopeState` commit/load round-trips within SQLite `i64` bounds
//! - Compare-and-swap (`StoreError::Conflict`) atomicity without partial writes
//! - Scope mismatch rejection (`StoreError::Unavailable`) without mutation
//! - Multi-scope isolation on a shared serving SQLite database
//! - Reference outbox sequence preservation (`ORDER BY seq`) and boundary timestamps

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use proptest::prelude::*;
use serde_json::{Value as Json, json};

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::EnvelopeId;
use id_core::vfs_location::ArchiveMember;

use id_store::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationState, ScopeCursor,
};
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_manifest::{EpochKey, ManifestRecord, PreviousManifest, RecordKind};
use id_store::vfs_projector::{ReferenceSignal, ScopeState, ScopeStore, SignalKind, StoreError};
use id_store::vfs_rows::{Presentation, PresentationTable};
use id_store::vfs_turso_store::TursoStore;

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

#[derive(Clone, Debug)]
struct InMemorySqliteTransport {
    db: Arc<Mutex<rusqlite::Connection>>,
}

impl InMemorySqliteTransport {
    fn open_in_memory() -> Result<Self, TestCaseError> {
        let conn = rusqlite::Connection::open_in_memory().map_err(err_case)?;
        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
        })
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
                .map_or(SqliteValue::Null, |txt| SqliteValue::Text(txt.to_owned())),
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
            SqliteValue::Text(txt) => json!({"type": "text", "value": txt}),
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
        loop {
            match query.next() {
                Ok(Some(row)) => {
                    let mut values = Vec::with_capacity(column_count);
                    for idx in 0..column_count {
                        let cell = match row.get::<_, rusqlite::types::Value>(idx) {
                            Ok(val) => val,
                            Err(err) => {
                                return json!({
                                    "type": "error",
                                    "error": {"message": err.to_string(), "code": "SQLITE_ERROR"},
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
        let db = self
            .db
            .lock()
            .map_err(|_| TursoError::Protocol("mutex poisoned".to_owned()))?;
        let requests = request
            .get("requests")
            .and_then(Json::as_array)
            .ok_or_else(|| TursoError::Protocol("missing requests array".to_owned()))?;
        let mut results = Vec::with_capacity(requests.len());
        for item in requests {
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
                        "unknown pipeline request {other:?}"
                    )));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "audit-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

fn content_id_from_byte(seed: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [seed; 32])
}

fn envelope_id_from_byte(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(content_id_from_byte(seed))
}

fn build_state(
    namespace: &str,
    tenant_scope: &str,
    head_generation: u64,
    tombstone_seq: u64,
    observed_at: u64,
    access_class: AccessClass,
    include_tombstone_only: bool,
    include_archive: bool,
    include_previous: bool,
    outbox_count: usize,
) -> Result<ScopeState, TestCaseError> {
    let head_snap = envelope_id_from_byte(11);
    let tomb_id = envelope_id_from_byte(22);
    let asserted_cid = content_id_from_byte(33);
    let asserted_loc = TypedLocator::parse_tagged("laptop/workstation/docs/report.md")
        .map_err(err_case)?;

    let cursor = ScopeCursor {
        head_generation: Some(head_generation),
        head_snapshot_id: Some(head_snap),
        last_tombstone_basis: Some(head_generation),
        last_tombstone_sequence: Some(tombstone_seq),
    };

    let asserted_state = match access_class {
        AccessClass::StoredUnverified => LocationState::Unverified,
        AccessClass::Public | AccessClass::Scope => LocationState::Fresh,
    };

    let mut entries = vec![LocationEntry {
        content_id: asserted_cid,
        locator: asserted_loc.clone(),
        state: asserted_state,
        occurrence_ref: Some("occ-1".to_owned()),
        source_version_ref: Some("ver-1".to_owned()),
        observed_at,
        access_class: Some(access_class),
        signer: "signer-alpha".to_owned(),
        asserted_by: Some(head_snap),
        asserted_generation: Some(head_generation),
        tombstoned_by: None,
    }];

    if include_tombstone_only {
        let tomb_loc = TypedLocator::parse_tagged("laptop/workstation/docs/retired.md")
            .map_err(err_case)?;
        entries.push(LocationEntry {
            content_id: content_id_from_byte(44),
            locator: tomb_loc,
            state: LocationState::Deleted,
            occurrence_ref: None,
            source_version_ref: None,
            observed_at,
            access_class: None,
            signer: "signer-alpha".to_owned(),
            asserted_by: None,
            asserted_generation: None,
            tombstoned_by: Some(tomb_id),
        });
    }

    let snap_epoch = EpochKey {
        generation: head_generation,
        rank: 0,
        sequence: 0,
    };
    let tomb_epoch = EpochKey {
        generation: head_generation,
        rank: 1,
        sequence: tombstone_seq,
    };
    let mut folded = BTreeMap::new();
    folded.insert(snap_epoch, head_snap.content_id().to_string());
    folded.insert(tomb_epoch, tomb_id.content_id().to_string());

    let index = LocationIndex::from_entries(
        namespace,
        tenant_scope,
        cursor,
        Some((tomb_epoch.generation, tomb_epoch.rank, tomb_epoch.sequence)),
        entries,
    )
    .map_err(err_case)?;

    let mut presentations = PresentationTable::new();
    presentations.restore(
        asserted_cid.to_string(),
        asserted_loc.to_tagged_string(),
        Presentation {
            snapshot_id: head_snap,
            display_path: Some("/docs/report.md".to_owned()),
            filename: Some("report.md".to_owned()),
            host: "workstation".to_owned(),
            produced_by: Some("harvester-v1".to_owned()),
            archive_member: if include_archive {
                Some(ArchiveMember {
                    path: "inner/file.txt".to_owned(),
                    offset: 128,
                    length: 512,
                })
            } else {
                None
            },
            metadata_artifact_id: Some("meta-01".to_owned()),
        },
    );

    let unsealed = vec![
        ManifestRecord {
            id: head_snap.content_id().to_string(),
            key: "records/snap-0.cbor".to_owned(),
            kind: RecordKind::Snapshot,
            order: snap_epoch,
        },
        ManifestRecord {
            id: tomb_id.content_id().to_string(),
            key: "records/tomb-0.cbor".to_owned(),
            kind: RecordKind::Tombstone,
            order: tomb_epoch,
        },
    ];

    let mut outbox = Vec::with_capacity(outbox_count);
    for idx in 0..outbox_count {
        let idx_u64 = u64::try_from(idx).map_err(err_case)?;
        let kind = if idx % 2 == 0 {
            SignalKind::Assert
        } else {
            SignalKind::Release
        };
        outbox.push(ReferenceSignal {
            namespace: namespace.to_owned(),
            tenant_scope: tenant_scope.to_owned(),
            epoch: EpochKey {
                generation: head_generation,
                rank: 1,
                sequence: idx_u64,
            },
            locator: format!("laptop/workstation/docs/item-{idx}.md"),
            content_id: content_id_from_byte(50_u8.wrapping_add(u8::try_from(idx).unwrap_or(0)))
                .to_string(),
            kind,
            cause: format!("cause-{idx}"),
        });
    }

    let previous = if include_previous {
        Some(PreviousManifest {
            epoch: snap_epoch,
            manifest_id: "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .to_owned(),
        })
    } else {
        None
    };

    Ok(ScopeState::from_parts(
        index,
        presentations,
        folded,
        unsealed,
        outbox,
        previous,
    ))
}

fn access_class_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn turso_store_roundtrip_preserves_scope_state_within_i64_bounds(
        namespace in "[a-z][a-z0-9_-]{1,12}",
        tenant_scope in "[a-z][a-z0-9_-]{1,12}",
        head_generation in 1_u64..10_000_u64,
        tombstone_seq in 0_u64..10_000_u64,
        observed_at in 0_u64..=(i64::MAX as u64),
        access_class in access_class_strategy(),
        include_tombstone_only in any::<bool>(),
        include_archive in any::<bool>(),
        include_previous in any::<bool>(),
        outbox_count in 0_usize..=4_usize,
    ) {
        let transport = InMemorySqliteTransport::open_in_memory()?;
        let mut store = TursoStore::open(transport.clone(), &namespace, &tenant_scope)
            .map_err(err_case)?;
        prop_assert_eq!(store.scope(), (namespace.as_str(), tenant_scope.as_str()));
        prop_assert!(store.load().is_none());

        let state = build_state(
            &namespace,
            &tenant_scope,
            head_generation,
            tombstone_seq,
            observed_at,
            access_class,
            include_tombstone_only,
            include_archive,
            include_previous,
            outbox_count,
        )?;
        store.commit(None, &state).map_err(err_case)?;

        let reopened = TursoStore::open(transport, &namespace, &tenant_scope)
            .map_err(err_case)?;
        let loaded = reopened
            .load()
            .ok_or_else(|| TestCaseError::fail("expected committed state to reload"))?;

        prop_assert_eq!(loaded.cursor(), state.cursor());
        prop_assert_eq!(loaded.index().entries().count(), state.index().entries().count());
        prop_assert_eq!(loaded.presentations().len(), state.presentations().len());
        prop_assert_eq!(loaded.folded(), state.folded());
        prop_assert_eq!(loaded.unsealed(), state.unsealed());
        prop_assert_eq!(loaded.outbox(), state.outbox());
        prop_assert_eq!(loaded.previous(), state.previous());
    }

    #[test]
    fn turso_store_cas_conflict_writes_nothing(
        first_generation in 1_u64..500_u64,
        second_generation in 501_u64..1_000_u64,
        wrong_generation in 1_001_u64..1_500_u64,
    ) {
        let transport = InMemorySqliteTransport::open_in_memory()?;
        let mut store = TursoStore::open(transport, "ns-cas", "tenant-cas").map_err(err_case)?;

        let first = build_state(
            "ns-cas",
            "tenant-cas",
            first_generation,
            1,
            1_700_000_000,
            AccessClass::Scope,
            true,
            false,
            true,
            2,
        )?;
        store.commit(None, &first).map_err(err_case)?;

        let second = build_state(
            "ns-cas",
            "tenant-cas",
            second_generation,
            2,
            1_700_000_500,
            AccessClass::Public,
            false,
            true,
            false,
            3,
        )?;

        // Stale None expectation must fail with Conflict.
        prop_assert_eq!(store.commit(None, &second), Err(StoreError::Conflict));

        // Wrong cursor expectation must also fail with Conflict.
        let wrong_cursor = ScopeCursor {
            head_generation: Some(wrong_generation),
            head_snapshot_id: Some(envelope_id_from_byte(11)),
            last_tombstone_basis: Some(wrong_generation),
            last_tombstone_sequence: Some(1),
        };
        prop_assert_eq!(
            store.commit(Some(&wrong_cursor), &second),
            Err(StoreError::Conflict)
        );

        // Committed state remains identical to `first`.
        let loaded = store
            .load()
            .ok_or_else(|| TestCaseError::fail("expected first state intact"))?;
        prop_assert_eq!(loaded.cursor(), first.cursor());
        prop_assert_eq!(loaded.outbox(), first.outbox());
    }

    #[test]
    fn turso_store_rejects_mismatched_scope_without_mutation(
        ns_a in "[a-z][a-z0-9]{1,8}",
        ns_b in "[a-z][a-z0-9]{1,8}",
        tenant in "[a-z][a-z0-9]{1,8}",
    ) {
        prop_assume!(ns_a != ns_b);
        let transport = InMemorySqliteTransport::open_in_memory()?;
        let mut store = TursoStore::open(transport, &ns_a, &tenant).map_err(err_case)?;

        let foreign = build_state(
            &ns_b,
            &tenant,
            1,
            0,
            1_000,
            AccessClass::Public,
            false,
            false,
            false,
            1,
        )?;
        prop_assert_eq!(store.commit(None, &foreign), Err(StoreError::Unavailable));
        prop_assert!(store.load().is_none());
    }

    #[test]
    fn turso_store_multi_scope_isolation(
        gen_a in 1_u64..100_u64,
        gen_b in 101_u64..200_u64,
        outbox_a in 1_usize..=3_usize,
        outbox_b in 1_usize..=3_usize,
    ) {
        let transport = InMemorySqliteTransport::open_in_memory()?;
        let mut store_a = TursoStore::open(transport.clone(), "ns-shared", "tenant-a")
            .map_err(err_case)?;
        let mut store_b = TursoStore::open(transport, "ns-shared", "tenant-b")
            .map_err(err_case)?;

        let state_a = build_state(
            "ns-shared",
            "tenant-a",
            gen_a,
            1,
            5_000,
            AccessClass::Scope,
            true,
            false,
            true,
            outbox_a,
        )?;
        let state_b = build_state(
            "ns-shared",
            "tenant-b",
            gen_b,
            7,
            9_000,
            AccessClass::Public,
            false,
            true,
            false,
            outbox_b,
        )?;

        store_a.commit(None, &state_a).map_err(err_case)?;
        store_b.commit(None, &state_b).map_err(err_case)?;

        let loaded_a = store_a
            .load()
            .ok_or_else(|| TestCaseError::fail("scope A missing"))?;
        let loaded_b = store_b
            .load()
            .ok_or_else(|| TestCaseError::fail("scope B missing"))?;

        prop_assert_eq!(loaded_a.cursor().head_generation, Some(gen_a));
        prop_assert_eq!(loaded_a.outbox().len(), outbox_a);
        prop_assert_eq!(loaded_b.cursor().head_generation, Some(gen_b));
        prop_assert_eq!(loaded_b.outbox().len(), outbox_b);
    }

    #[test]
    fn turso_store_outbox_order_and_i64_max_boundary(
        outbox_count in 1_usize..=6_usize,
    ) {
        let transport = InMemorySqliteTransport::open_in_memory()?;
        let mut store = TursoStore::open(transport, "ns-boundary", "tenant-boundary")
            .map_err(err_case)?;

        let max_safe = i64::MAX as u64;
        let state = build_state(
            "ns-boundary",
            "tenant-boundary",
            max_safe,
            max_safe,
            max_safe,
            AccessClass::Public,
            false,
            false,
            false,
            outbox_count,
        )?;
        store.commit(None, &state).map_err(err_case)?;

        let loaded = store
            .load()
            .ok_or_else(|| TestCaseError::fail("expected boundary state to reload"))?;
        prop_assert_eq!(loaded.cursor().head_generation, Some(max_safe));
        prop_assert_eq!(loaded.cursor().last_tombstone_sequence, Some(max_safe));
        prop_assert_eq!(loaded.outbox(), state.outbox());
    }
}
