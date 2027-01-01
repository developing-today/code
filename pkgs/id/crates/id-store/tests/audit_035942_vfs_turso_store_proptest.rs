//! Property-based tests for `id_store::vfs_turso_store` (`TursoStore::open`,
//! scope binding, `ScopeStore::load` on empty cursor, and `ScopeStore::commit`
//! conflict/unavailability handling over `PipelineTransport`).

use std::sync::{Arc, Mutex};

use id_store::location_index::{LocationIndex, ScopeCursor};
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_projector::{ScopeState, ScopeStore, StoreError};
use id_store::vfs_rows::PresentationTable;
use id_store::vfs_turso_store::TursoStore;
use proptest::prelude::*;
use serde_json::{Value as Json, json};

#[derive(Debug, Clone)]
struct StubVfsTransport {
    fail_all: bool,
    cursor_generation: Option<i64>,
    seen_sql: Arc<Mutex<Vec<String>>>,
}

impl StubVfsTransport {
    fn ok_empty() -> Self {
        Self {
            fail_all: false,
            cursor_generation: None,
            seen_sql: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl PipelineTransport for StubVfsTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        if self.fail_all {
            return Err(TursoError::Transport(
                "injected transport failure".to_owned(),
            ));
        }
        let Ok(text) = std::str::from_utf8(body) else {
            return Err(TursoError::Protocol("non-utf8 request".to_owned()));
        };
        let Ok(parsed) = serde_json::from_str::<Json>(text) else {
            return Err(TursoError::Protocol("invalid json".to_owned()));
        };
        let reqs = parsed
            .get("requests")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();

        let mut results = Vec::with_capacity(reqs.len());
        for req in reqs {
            let req_type = req.get("type").and_then(Json::as_str).unwrap_or("");
            if req_type == "close" {
                results.push(json!({"type": "ok", "response": {"type": "close"}}));
                continue;
            }
            let sql = req
                .get("stmt")
                .and_then(|s| s.get("sql"))
                .and_then(Json::as_str)
                .unwrap_or("");
            if let Ok(mut guard) = self.seen_sql.lock() {
                guard.push(sql.to_owned());
            }

            let rows = if sql.contains("FROM vfs_scope_cursor") {
                match self.cursor_generation {
                    Some(generation) => vec![json!([
                        {"type": "integer", "value": generation.to_string()},
                        {"type": "null"},
                        {"type": "null"},
                        {"type": "null"}
                    ])],
                    None => Vec::new(),
                }
            } else {
                Vec::new()
            };

            results.push(json!({
                "type": "ok",
                "response": {
                    "type": "execute",
                    "result": {
                        "cols": [],
                        "rows": rows,
                        "affected_row_count": 0,
                        "last_insert_rowid": null
                    }
                }
            }));
        }

        let resp = json!({
            "baton": "vfs-stub-baton",
            "base_url": null,
            "results": results
        });
        serde_json::to_vec(&resp).map_err(|e| TursoError::Protocol(e.to_string()))
    }
}

fn empty_scope_state(ns: &str, scope: &str) -> Result<ScopeState, TestCaseError> {
    let index = LocationIndex::from_entries(
        ns.to_owned(),
        scope.to_owned(),
        ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        },
        None,
        Vec::new(),
    )
    .map_err(|e| TestCaseError::fail(format!("LocationIndex::from_entries failed: {e:?}")))?;
    Ok(ScopeState::from_parts(
        index,
        PresentationTable::new(),
        std::collections::BTreeMap::new(),
        Vec::new(),
        Vec::new(),
        None,
    ))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `TursoStore::open` must bind `(namespace, tenant_scope)` verbatim,
    /// execute schema DDL, and return `None` from `ScopeStore::load` when no
    /// cursor row has been committed yet.
    #[test]
    fn prop_open_binds_scope_and_empty_store_loads_none(
        ns in "[a-z][a-z0-9_-]{0,15}",
        scope in "[a-z][a-z0-9_-]{0,15}",
    ) {
        let transport = StubVfsTransport::ok_empty();
        let seen = Arc::clone(&transport.seen_sql);
        let Ok(store) = TursoStore::open(transport, &ns, &scope) else {
            return Err(TestCaseError::fail("TursoStore::open failed"));
        };
        prop_assert_eq!(store.scope(), (ns.as_str(), scope.as_str()));
        prop_assert!(store.load().is_none());

        let Ok(guard) = seen.lock() else {
            return Err(TestCaseError::fail("mutex poisoned"));
        };
        prop_assert!(guard.iter().any(|s| s.contains("CREATE TABLE IF NOT EXISTS vfs_locations")));
        prop_assert!(guard.iter().any(|s| s.contains("CREATE TABLE IF NOT EXISTS vfs_scope_cursor")));
    }

    /// Transport failures during `TursoStore::open` must map to
    /// `Err(StoreError::Unavailable)`.
    #[test]
    fn prop_open_maps_transport_error_to_unavailable(
        ns in "[a-z]{1,8}",
        scope in "[a-z]{1,8}",
    ) {
        let transport = StubVfsTransport {
            fail_all: true,
            cursor_generation: None,
            seen_sql: Arc::new(Mutex::new(Vec::new())),
        };
        let res = TursoStore::open(transport, &ns, &scope);
        prop_assert!(matches!(res, Err(StoreError::Unavailable)));
    }

    /// `ScopeStore::commit` must reject stale expected cursors with
    /// `Err(StoreError::Conflict)` and roll back without rewriting scope tables.
    #[test]
    fn prop_commit_rejects_stale_cursor_with_conflict(
        ns in "[a-z]{1,8}",
        scope in "[a-z]{1,8}",
        committed_gen in 1_i64..=100_000,
    ) {
        let transport = StubVfsTransport {
            fail_all: false,
            cursor_generation: Some(committed_gen),
            seen_sql: Arc::new(Mutex::new(Vec::new())),
        };
        let seen = Arc::clone(&transport.seen_sql);
        let Ok(mut store) = TursoStore::open(transport, &ns, &scope) else {
            return Err(TestCaseError::fail("TursoStore::open failed"));
        };
        let state = empty_scope_state(&ns, &scope)?;

        // Expected cursor is None (empty), while committed cursor has head_generation = Some(committed_gen).
        let res = store.commit(None, &state);
        prop_assert!(matches!(res, Err(StoreError::Conflict)));

        let Ok(guard) = seen.lock() else {
            return Err(TestCaseError::fail("mutex poisoned"));
        };
        prop_assert!(guard.iter().any(|s| s == "ROLLBACK"));
        prop_assert!(!guard.iter().any(|s| s.starts_with("DELETE FROM vfs_locations")));
    }
}
