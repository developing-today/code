//! Additive property-based audit suite for `id_store::vfs_turso_store`
//! (run `205556`, Refs #4405, #20785, #18489, #14179, #14178).
//!
//! Exercises `TursoStore` over an in-memory SQLite `PipelineTransport`
//! stand-in to verify scope binding, single-writer compare-and-swap
//! conflict handling, scope-mismatch rejection, multi-scope isolation,
//! reopen round-trip fidelity, and transport fault rollback.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use proptest::prelude::*;
use serde_json::{Value as Json, json};

use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::location_index::{LocationIndex, ScopeCursor};
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_projector::{ScopeState, ScopeStore, StoreError};
use id_store::vfs_rows::PresentationTable;
use id_store::vfs_turso_store::TursoStore;

/// In-memory SQLite stand-in for the Turso `/v2/pipeline` endpoint.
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

    fn execute_stmt(db: &rusqlite::Connection, stmt: &Json) -> Json {
        let sql = stmt.get("sql").and_then(Json::as_str).unwrap_or("");
        let args: Vec<rusqlite::types::Value> = stmt
            .get("args")
            .and_then(Json::as_array)
            .map(|items| items.iter().map(Self::sqlite_value).collect())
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
        let col_count = prepared.column_count();
        if col_count == 0 {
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
        let cols: Vec<Json> = (0..col_count)
            .map(|idx| json!({"name": prepared.column_name(idx).unwrap_or("")}))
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
            let mut vals = Vec::with_capacity(col_count);
            for idx in 0..col_count {
                vals.push(Self::protocol_value(
                    row.get::<_, rusqlite::types::Value>(idx).unwrap(),
                ));
            }
            rows.push(Json::Array(vals));
        }
        json!({
            "type": "ok",
            "response": {
                "type": "execute",
                "result": {
                    "cols": cols,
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
        let req: Json =
            serde_json::from_slice(body).map_err(|err| TursoError::Protocol(err.to_string()))?;
        let db = self.db.lock().unwrap();
        let mut results = Vec::new();
        for item in req
            .get("requests")
            .and_then(Json::as_array)
            .ok_or_else(|| TursoError::Protocol("missing requests array".to_owned()))?
        {
            match item.get("type").and_then(Json::as_str) {
                Some("execute") => {
                    let stmt = item.get("stmt").cloned().unwrap_or(Json::Null);
                    results.push(Self::execute_stmt(&db, &stmt));
                }
                Some("close") => {
                    results.push(json!({"type": "ok", "response": {"type": "close"}}));
                }
                other => {
                    return Err(TursoError::Protocol(format!(
                        "unknown pipeline request type {other:?}"
                    )));
                }
            }
        }
        serde_json::to_vec(&json!({"baton": "audit-baton", "results": results}))
            .map_err(|err| TursoError::Protocol(err.to_string()))
    }
}

/// Transport that always fails with a transport-level error.
#[derive(Clone, Debug)]
struct FailingTransport;

impl PipelineTransport for FailingTransport {
    fn pipeline(&self, _body: &[u8]) -> Result<Vec<u8>, TursoError> {
        Err(TursoError::Transport(
            "injected transport failure".to_owned(),
        ))
    }
}

fn scope_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn non_saturating_opt_u64() -> impl Strategy<Value = Option<u64>> {
    prop::option::of(0u64..=i64::MAX.cast_unsigned())
}

fn arb_cursor() -> impl Strategy<Value = ScopeCursor> {
    (
        non_saturating_opt_u64(),
        prop::array::uniform32(any::<u8>()),
        non_saturating_opt_u64(),
        non_saturating_opt_u64(),
    )
        .prop_map(
            |(head_generation, head_digest, last_tombstone_basis, sequence)| ScopeCursor {
                head_generation,
                // Production invariants (location_index.rs:1199-1213):
                // head_snapshot_id is present exactly when a head
                // generation is, and the tombstone sequence exactly when
                // a tombstone basis is.
                head_snapshot_id: head_generation.map(|_| {
                    EnvelopeId::from_content_id(ContentId::new(
                        HashProfile::RawBlake3_256,
                        head_digest,
                    ))
                }),
                last_tombstone_basis,
                last_tombstone_sequence: last_tombstone_basis.map(|_| sequence.unwrap_or(0)),
            },
        )
}

fn make_empty_state(namespace: &str, tenant_scope: &str, cursor: ScopeCursor) -> ScopeState {
    let index = LocationIndex::from_entries(
        namespace.to_owned(),
        tenant_scope.to_owned(),
        cursor,
        None,
        Vec::new(),
    )
    .unwrap();
    ScopeState::from_parts(
        index,
        PresentationTable::default(),
        BTreeMap::new(),
        Vec::new(),
        Vec::new(),
        None,
    )
}

proptest! {
    #[test]
    fn open_binds_scope_and_starts_empty(
        ns in scope_ident(),
        tenant in scope_ident(),
    ) {
        let transport = InMemorySqliteTransport::new();
        let store = TursoStore::open(transport, &ns, &tenant).unwrap();
        prop_assert_eq!(store.scope(), (ns.as_str(), tenant.as_str()));
        prop_assert!(store.load().is_none());
    }

    #[test]
    fn commit_then_reopen_round_trips_cursor_state(
        ns in scope_ident(),
        tenant in scope_ident(),
        c1 in arb_cursor(),
        c2 in arb_cursor(),
    ) {
        let transport = InMemorySqliteTransport::new();
        let mut store = TursoStore::open(transport.clone(), &ns, &tenant).unwrap();

        let state1 = make_empty_state(&ns, &tenant, c1.clone());
        store.commit(None, &state1).unwrap();

        let reopened1 = TursoStore::open(transport.clone(), &ns, &tenant).unwrap();
        let loaded1 = reopened1.load().expect("committed state should load");
        prop_assert_eq!(loaded1, state1);

        let state2 = make_empty_state(&ns, &tenant, c2);
        store.commit(Some(&c1), &state2).unwrap();

        let reopened2 = TursoStore::open(transport, &ns, &tenant).unwrap();
        let loaded2 = reopened2.load().expect("second committed state should load");
        prop_assert_eq!(loaded2, state2);
    }

    #[test]
    fn cas_conflict_leaves_committed_state_intact(
        ns in scope_ident(),
        tenant in scope_ident(),
        c1 in arb_cursor(),
        mut stale in arb_cursor(),
        c2 in arb_cursor(),
    ) {
        if stale == c1 {
            stale.head_generation = Some(
                c1.head_generation
                    .map_or(1, |v| v.saturating_add(1).min(i64::MAX.cast_unsigned())),
            );
            if stale.head_snapshot_id.is_none() {
                stale.head_snapshot_id = Some(EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    [0x5a; 32],
                )));
            }
            if stale == c1 {
                stale.head_generation = Some(0);
            }
        }
        let transport = InMemorySqliteTransport::new();
        let mut store = TursoStore::open(transport, &ns, &tenant).unwrap();

        let state1 = make_empty_state(&ns, &tenant, c1);
        store.commit(None, &state1).unwrap();

        let state2 = make_empty_state(&ns, &tenant, c2);
        let res = store.commit(Some(&stale), &state2);
        prop_assert_eq!(res, Err(StoreError::Conflict));
        prop_assert_eq!(store.load(), Some(state1));
    }

    #[test]
    fn commit_rejects_mismatched_scope_without_mutation(
        ns in scope_ident(),
        tenant in scope_ident(),
        other_ns in scope_ident(),
        cursor in arb_cursor(),
    ) {
        prop_assume!(ns != other_ns);
        let transport = InMemorySqliteTransport::new();
        let mut store = TursoStore::open(transport, &ns, &tenant).unwrap();

        let wrong_state = make_empty_state(&other_ns, &tenant, cursor);
        let res = store.commit(None, &wrong_state);
        prop_assert_eq!(res, Err(StoreError::Unavailable));
        prop_assert!(store.load().is_none());
    }

    #[test]
    fn distinct_scopes_sharing_database_are_isolated(
        ns_a in scope_ident(),
        ns_b in scope_ident(),
        tenant in scope_ident(),
        c_a in arb_cursor(),
        c_b in arb_cursor(),
    ) {
        prop_assume!(ns_a != ns_b);
        let transport = InMemorySqliteTransport::new();
        let mut store_a = TursoStore::open(transport.clone(), &ns_a, &tenant).unwrap();
        let mut store_b = TursoStore::open(transport, &ns_b, &tenant).unwrap();

        let state_a = make_empty_state(&ns_a, &tenant, c_a);
        let state_b = make_empty_state(&ns_b, &tenant, c_b);

        store_a.commit(None, &state_a).unwrap();
        prop_assert!(store_b.load().is_none());

        store_b.commit(None, &state_b).unwrap();
        prop_assert_eq!(store_a.load(), Some(state_a));
        prop_assert_eq!(store_b.load(), Some(state_b));
    }
}

#[test]
fn failing_transport_returns_unavailable_on_open() {
    let res = TursoStore::open(FailingTransport, "ns-fail", "tenant-fail");
    assert_eq!(res.unwrap_err(), StoreError::Unavailable);
}
