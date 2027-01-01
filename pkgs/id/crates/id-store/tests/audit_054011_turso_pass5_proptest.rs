//! Pass-5 property-based audit tests for `id_store::turso`.
//!
//! Covers `HttpTransport` URL validation and bearer-token `Debug` redaction,
//! `STORE_TABLES` / `SCHEMA_STATEMENTS` catalog invariants, `Connection`
//! transaction and close state-machine invariants, and `TenantStore` table-kind
//! enforcement without panicking.

use base64::Engine as _;
use id_store::turso::{
    Connection, HttpTransport, PipelineTransport, SCHEMA_STATEMENTS, STORE_TABLES, SqlValue,
    Statement, TENANT_STORE_FORMAT, TableKind, TenantStore, TursoError,
};
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
struct MockPipelineTransport;

impl PipelineTransport for MockPipelineTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let req: Json = serde_json::from_slice(body)
            .map_err(|err| TursoError::Protocol(format!("invalid request json: {err}")))?;
        let requests = req
            .get("requests")
            .and_then(Json::as_array)
            .ok_or_else(|| TursoError::Protocol("missing requests array".to_owned()))?;

        let mut results = Vec::with_capacity(requests.len());
        for item in requests {
            match item.get("type").and_then(Json::as_str) {
                Some("close") => {
                    results.push(json!({
                        "type": "ok",
                        "response": { "type": "close" }
                    }));
                }
                Some("execute") => {
                    let sql = item
                        .get("stmt")
                        .and_then(|stmt| stmt.get("sql"))
                        .and_then(Json::as_str)
                        .unwrap_or("");
                    let rows = if sql.contains("SELECT value FROM tenant_meta") {
                        let encoded = base64::engine::general_purpose::STANDARD
                            .encode(TENANT_STORE_FORMAT.as_bytes());
                        json!([[{ "type": "blob", "value": encoded }]])
                    } else {
                        json!([])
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
                other => {
                    return Err(TursoError::Protocol(format!(
                        "unexpected request type: {other:?}"
                    )));
                }
            }
        }

        let resp = json!({
            "baton": "mock-baton-054011",
            "results": results
        });
        serde_json::to_vec(&resp)
            .map_err(|err| TursoError::Protocol(format!("encode response: {err}")))
    }
}

fn valid_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,12}"
}

proptest! {
    #[test]
    fn http_transport_accepts_tls_and_loopback_and_redacts_token(
        label in valid_host_label(),
        token in "[A-Za-z0-9_\\-]{8,32}",
        use_libsql in any::<bool>(),
    ) {
        // A hyphen cannot occur in either debug URL below, so the token
        // can never appear there as a substring of the URL itself.
        let token = format!("tok-{token}");
        let scheme = if use_libsql { "libsql" } else { "https" };
        let url = format!("{scheme}://{label}.turso.io");
        let transport = HttpTransport::new(&url, token.clone());
        prop_assert!(transport.is_ok(), "expected valid URL {url} to succeed");
        if let Ok(t) = transport {
            let debug_repr = format!("{t:?}");
            prop_assert!(
                !debug_repr.contains(&token),
                "Debug output leaked bearer token"
            );
        }

        let loopback = HttpTransport::with_limits(
            "http://127.0.0.1:8080",
            token.clone(),
            Duration::from_secs(2),
            64 * 1024,
        );
        prop_assert!(loopback.is_ok(), "expected loopback http URL to succeed");
        if let Ok(t) = loopback {
            let debug_repr = format!("{t:?}");
            prop_assert!(
                !debug_repr.contains(&token),
                "Debug output leaked bearer token on loopback transport"
            );
        }
    }

    #[test]
    fn http_transport_rejects_plaintext_remote_and_invalid_schemes(
        label in valid_host_label(),
        scheme in prop_oneof![
            Just("http"),
            Just("ftp"),
            Just("ws"),
            Just("file"),
            Just("javascript"),
        ],
    ) {
        let url = format!("{scheme}://{label}.example.com");
        let res = HttpTransport::new(&url, "secret-token".to_owned());
        prop_assert!(
            matches!(res, Err(TursoError::Transport(_))),
            "expected Transport error for {url}, got {res:?}"
        );
    }

    #[test]
    fn connection_transaction_and_close_state_machine_holds(
        commit_first in any::<bool>(),
        sql_arg in any::<i64>(),
    ) {
        let mut conn = Connection::new(MockPipelineTransport);
        prop_assert!(!conn.in_transaction());

        prop_assert!(matches!(conn.commit(), Err(TursoError::Transaction(_))));
        prop_assert!(matches!(conn.rollback(), Err(TursoError::Transaction(_))));

        prop_assert!(conn.begin().is_ok());
        prop_assert!(conn.in_transaction());
        prop_assert!(matches!(conn.begin(), Err(TursoError::Transaction(_))));

        let stmt = Statement::with_args("SELECT ?", vec![SqlValue::Integer(sql_arg)]);
        prop_assert!(conn.execute(&stmt).is_ok());

        if commit_first {
            prop_assert!(conn.commit().is_ok());
        } else {
            prop_assert!(conn.rollback().is_ok());
        }
        prop_assert!(!conn.in_transaction());

        prop_assert!(conn.close().is_ok());
        prop_assert!(matches!(conn.begin(), Err(TursoError::Closed)));
        prop_assert!(matches!(conn.execute(&Statement::new("SELECT 1")), Err(TursoError::Closed)));
    }

    #[test]
    fn tenant_store_enforces_table_names_and_kinds(
        unknown_table in "unknown_[a-z]{3,10}",
        key in prop::collection::vec(any::<u8>(), 0..32),
        val in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let opened = TenantStore::open(MockPipelineTransport);
        prop_assert!(
            opened.is_ok(),
            "TenantStore::open should succeed with valid format row: {opened:?}"
        );
        let Ok(mut store) = opened else {
            return Ok(());
        };

        prop_assert!(matches!(
            store.get(&unknown_table, &key),
            Err(TursoError::UnknownTable(_))
        ));
        prop_assert!(matches!(
            store.multi_values(&unknown_table, &key),
            Err(TursoError::UnknownTable(_))
        ));

        // "events" is TableKind::Single; multimap calls must return WrongKind.
        let multi_values_wrong_kind = matches!(
            store.multi_values("events", &key),
            Err(TursoError::WrongKind { .. })
        );
        prop_assert!(multi_values_wrong_kind);
        let multi_put_wrong_kind = matches!(
            store.multi_put("events", &key, &val),
            Err(TursoError::WrongKind { .. })
        );
        prop_assert!(multi_put_wrong_kind);

        // "groups" is TableKind::Multi; single-value calls must return WrongKind.
        let get_wrong_kind = matches!(
            store.get("groups", &key),
            Err(TursoError::WrongKind { .. })
        );
        prop_assert!(get_wrong_kind);
        let put_wrong_kind = matches!(
            store.put("groups", &key, &val),
            Err(TursoError::WrongKind { .. })
        );
        prop_assert!(put_wrong_kind);
    }
}

#[test]
fn store_tables_catalog_and_schema_constants_are_well_formed() {
    assert_eq!(TENANT_STORE_FORMAT, "id.tenant.store.v1");
    assert!(!SCHEMA_STATEMENTS.is_empty());
    let mut seen = BTreeSet::new();
    let mut has_single = false;
    let mut has_multi = false;
    for table in STORE_TABLES {
        assert!(!table.name.is_empty());
        assert!(seen.insert(table.name), "duplicate table {}", table.name);
        match table.kind {
            TableKind::Single => has_single = true,
            TableKind::Multi => has_multi = true,
        }
    }
    assert!(has_single && has_multi);
}
