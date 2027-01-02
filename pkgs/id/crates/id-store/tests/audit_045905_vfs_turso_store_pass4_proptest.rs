//! Pass-4 property-based audit tests for `id_store::vfs_turso_store`.
//!
//! Refs #14178, #14179, #18489.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use id_store::location_index::{LocationIndex, ScopeCursor};
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_projector::{ScopeState, ScopeStore, StoreError};
use id_store::vfs_rows::PresentationTable;
use id_store::vfs_turso_store::TursoStore;
use proptest::prelude::*;
use serde_json::{Value as Json, json};

#[derive(Debug, Clone)]
struct RecordingTransport {
    fail_all: bool,
    cursor_row: Option<Vec<Json>>,
    recorded_sql: Arc<Mutex<Vec<String>>>,
}

impl RecordingTransport {
    fn empty_ok() -> Self {
        Self {
            fail_all: false,
            cursor_row: None,
            recorded_sql: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl PipelineTransport for RecordingTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        if self.fail_all {
            return Err(TursoError::Transport("injected failure".to_owned()));
        }
        let text =
            std::str::from_utf8(body).map_err(|e| TursoError::Protocol(format!("utf8: {e}")))?;
        let parsed: Json =
            serde_json::from_str(text).map_err(|e| TursoError::Protocol(format!("json: {e}")))?;
        let reqs = parsed
            .get("requests")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();

        let mut results = Vec::with_capacity(reqs.len());
        for req in reqs {
            if req.get("type").and_then(Json::as_str) == Some("close") {
                results.push(json!({"type": "ok", "response": {"type": "close"}}));
                continue;
            }
            let sql = req
                .get("stmt")
                .and_then(|s| s.get("sql"))
                .and_then(Json::as_str)
                .unwrap_or("");
            if let Ok(mut guard) = self.recorded_sql.lock() {
                guard.push(sql.to_owned());
            }
            let rows = if sql.contains("FROM vfs_scope_cursor") {
                self.cursor_row
                    .clone()
                    .map_or_else(Vec::new, |r| vec![Json::Array(r)])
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
        serde_json::to_vec(&json!({
            "baton": "pass4-baton",
            "base_url": null,
            "results": results
        }))
        .map_err(|e| TursoError::Protocol(e.to_string()))
    }
}

fn scope_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

proptest! {
    #[test]
    fn open_applies_schema_binds_scope_and_maps_transport_error(
        ns in scope_token(),
        tenant in scope_token(),
    ) {
        let transport = RecordingTransport::empty_ok();
        let seen = transport.recorded_sql.clone();
        let store = TursoStore::open(transport, &ns, &tenant).unwrap();
        prop_assert_eq!(store.scope(), (ns.as_str(), tenant.as_str()));

        // Schema has 11 DDL statements (7 tables + 4 indexes).
        let sqls = seen.lock().unwrap().clone();
        prop_assert_eq!(sqls.len(), 11);
        prop_assert!(sqls.iter().any(|s| s.contains("vfs_locations")));
        prop_assert!(sqls.iter().any(|s| s.contains("vfs_scope_cursor")));

        // Empty cursor loads as None.
        prop_assert!(store.load().is_none());

        // Transport failure on open maps to StoreError::Unavailable.
        let failing = RecordingTransport {
            fail_all: true,
            cursor_row: None,
            recorded_sql: Arc::new(Mutex::new(Vec::new())),
        };
        prop_assert_eq!(
            TursoStore::open(failing, &ns, &tenant).unwrap_err(),
            StoreError::Unavailable
        );
    }

    #[test]
    fn load_fails_closed_on_corrupt_head_snapshot_id_in_cursor(
        ns in scope_token(),
        tenant in scope_token(),
        bad_id in "[a-z0-9_-]{1,20}",
        head_gen in 0i64..10_000i64,
    ) {
        let transport = RecordingTransport {
            fail_all: false,
            cursor_row: Some(vec![
                json!({"type": "integer", "value": head_gen.to_string()}),
                json!({"type": "text", "value": bad_id}),
                json!({"type": "null"}),
                json!({"type": "null"}),
            ]),
            recorded_sql: Arc::new(Mutex::new(Vec::new())),
        };
        let store = TursoStore::open(transport, &ns, &tenant).unwrap();
        // Non-`content/...` head_snapshot_id must fail closed as None.
        prop_assert!(store.load().is_none());
    }

    #[test]
    fn commit_rejects_mismatched_cursor_with_conflict_and_rolls_back(
        ns in scope_token(),
        tenant in scope_token(),
        committed_gen in 1i64..1000i64,
    ) {
        let transport = RecordingTransport {
            fail_all: false,
            cursor_row: Some(vec![
                json!({"type": "integer", "value": committed_gen.to_string()}),
                json!({"type": "null"}),
                json!({"type": "null"}),
                json!({"type": "null"}),
            ]),
            recorded_sql: Arc::new(Mutex::new(Vec::new())),
        };
        let seen = transport.recorded_sql.clone();
        let mut store = TursoStore::open(transport, &ns, &tenant).unwrap();

        let state = ScopeState::from_parts(
            LocationIndex::new(ns.clone(), tenant.clone()).unwrap(),
            PresentationTable::new(),
            BTreeMap::new(),
            Vec::new(),
            Vec::new(),
            None,
        );
        // Expected cursor is None while DB reports Some(committed_gen) -> Conflict.
        let res = store.commit(None, &state);
        prop_assert_eq!(res, Err(StoreError::Conflict));

        let sqls = seen.lock().unwrap().clone();
        prop_assert!(sqls.iter().any(|s| s.eq_ignore_ascii_case("ROLLBACK")));
        prop_assert!(!sqls.iter().any(|s| s.contains("INSERT INTO vfs_locations")));

        // Expected cursor with wrong generation also conflicts.
        let wrong_cursor = ScopeCursor {
            head_generation: Some(u64::try_from(committed_gen).unwrap().saturating_add(1)),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert_eq!(store.commit(Some(&wrong_cursor), &state), Err(StoreError::Conflict));
    }
}
