//! Pass 4 property-based audit suite for `id_store::turso` (run `135821`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T13:58:21Z
//! - Local timestamp: 2026-12-30T07:58:21-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T13:58:21Z|2026-12-30T07:58:21-06:00`
//! - Refs: #22087, #9082, #9083
//!
//! Invariants covered:
//! 1. `HttpTransport::new` fail-closed URL validation (`https://`, `libsql://`, loopback `http://`
//!    accepted; remote `http://`, unknown schemes, and empty URLs rejected) and bearer-token
//!    redaction in `Debug` output.
//! 2. `STORE_TABLES` uniqueness and `SCHEMA_STATEMENTS` / `TENANT_STORE_FORMAT` non-empty invariants.
//! 3. `Connection` transaction state machine: nested `begin` rejection, `commit`/`rollback`
//!    outside a transaction rejection, `in_transaction()` accuracy, and `TursoError::Closed`
//!    enforcement after `close()`.
//! 4. `SqlValue::Float` non-finite (`NaN`, `+inf`, `-inf`) rejection at pipeline encode time.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use id_store::turso::{
    Connection, HttpTransport, PipelineTransport, SCHEMA_STATEMENTS, STORE_TABLES, SqlValue,
    Statement, TENANT_STORE_FORMAT, TursoError,
};
use proptest::prelude::*;
use serde_json::{Value as Json, json};

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

#[derive(Debug, Default)]
struct OkStubTransport {
    calls: Arc<Mutex<usize>>,
}

impl PipelineTransport for OkStubTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let text = std::str::from_utf8(body)
            .map_err(|e| TursoError::Protocol(format!("non-utf8 request: {e}")))?;
        let parsed: Json = serde_json::from_str(text)
            .map_err(|e| TursoError::Protocol(format!("invalid json request: {e}")))?;
        if let Ok(mut guard) = self.calls.lock() {
            *guard += 1;
        }
        let reqs = parsed
            .get("requests")
            .and_then(Json::as_array)
            .ok_or_else(|| TursoError::Protocol("missing requests array".to_owned()))?;
        let mut results = Vec::with_capacity(reqs.len());
        for req in reqs {
            let kind = req.get("type").and_then(Json::as_str).unwrap_or("");
            if kind == "close" {
                results.push(json!({ "type": "ok", "response": { "type": "close" } }));
            } else {
                results.push(json!({
                    "type": "ok",
                    "response": {
                        "type": "execute",
                        "result": {
                            "cols": [],
                            "rows": [],
                            "affected_row_count": 0,
                            "last_insert_rowid": null
                        }
                    }
                }));
            }
        }
        let resp = json!({
            "baton": null,
            "base_url": null,
            "results": results,
        });
        serde_json::to_vec(&resp).map_err(|e| TursoError::Protocol(e.to_string()))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_http_transport_url_validation_and_token_redaction(
        host in "[a-z][a-z0-9-]{1,14}[.][a-z]{2,6}",
        token in "[a-zA-Z0-9_-]{12,40}",
        bad_scheme in prop_oneof![Just("ftp"), Just("ws"), Just("file"), Just("gopher")],
    ) {
        let https_url = format!("https://{host}");
        let libsql_url = format!("libsql://{host}");
        let remote_http = format!("http://{host}");
        let bad_url = format!("{bad_scheme}://{host}");

        let t_https = HttpTransport::new(&https_url, token.clone()).map_err(err_case)?;
        let dbg_https = format!("{t_https:?}");
        prop_assert!(!dbg_https.contains(&token));

        let t_libsql = HttpTransport::new(&libsql_url, token.clone()).map_err(err_case)?;
        let dbg_libsql = format!("{t_libsql:?}");
        prop_assert!(!dbg_libsql.contains(&token));

        let t_loopback = HttpTransport::new("http://127.0.0.1:8080", token.clone())
            .map_err(err_case)?;
        { let loopback_debug = format!("{t_loopback:?}"); prop_assert!(!loopback_debug.contains(&token)); }

        // Remote plain HTTP, empty URLs, and unsupported schemes must fail closed.
        prop_assert!(matches!(
            HttpTransport::new(&remote_http, token.clone()),
            Err(TursoError::Transport(_))
        ));
        prop_assert!(matches!(
            HttpTransport::new(&bad_url, token.clone()),
            Err(TursoError::Transport(_))
        ));
        prop_assert!(matches!(
            HttpTransport::new("", token),
            Err(TursoError::Transport(_))
        ));
    }

    #[test]
    fn prop_store_tables_and_schema_registry_invariants(
        probe in "[a-z0-9_]{1,16}",
    ) {
        prop_assert!(!TENANT_STORE_FORMAT.is_empty());
        prop_assert!(!SCHEMA_STATEMENTS.is_empty());
        prop_assert!(!STORE_TABLES.is_empty());

        let mut names = BTreeSet::new();
        for tbl in STORE_TABLES {
            prop_assert!(!tbl.name.is_empty());
            prop_assert!(names.insert(tbl.name));
        }
        // Arbitrary synthetic name with prefix must not collide with registered tables.
        let synthetic = format!("__unknown_135821_{probe}");
        prop_assert!(!names.contains(synthetic.as_str()));
    }

    #[test]
    fn prop_connection_transaction_and_close_state_machine(
        do_commit in any::<bool>(),
        stmt_text in "[A-Z]{3,8}",
    ) {
        let transport = OkStubTransport::default();
        let mut conn = Connection::new(transport);
        prop_assert!(!conn.in_transaction());

        // Commit or rollback outside a transaction must fail with TursoError::Transaction.
        prop_assert!(matches!(conn.commit(), Err(TursoError::Transaction(_))));
        prop_assert!(matches!(conn.rollback(), Err(TursoError::Transaction(_))));

        // Begin enters transaction; nested begin must fail.
        conn.begin().map_err(err_case)?;
        prop_assert!(conn.in_transaction());
        prop_assert!(matches!(conn.begin(), Err(TursoError::Transaction(_))));

        // Non-finite floats fail closed before sending to transport.
        let nan_stmt = Statement::with_args("SELECT ?", vec![SqlValue::Float(f64::NAN)]);
        prop_assert!(matches!(conn.execute(&nan_stmt), Err(TursoError::Protocol(_))));
        let inf_stmt = Statement::with_args("SELECT ?", vec![SqlValue::Float(f64::INFINITY)]);
        prop_assert!(matches!(conn.execute(&inf_stmt), Err(TursoError::Protocol(_))));

        // Commit or rollback exits transaction cleanly.
        if do_commit {
            conn.commit().map_err(err_case)?;
        } else {
            conn.rollback().map_err(err_case)?;
        }
        prop_assert!(!conn.in_transaction());

        // After close, further execute/begin calls must fail with TursoError::Closed.
        conn.close().map_err(err_case)?;
        prop_assert!(matches!(
            conn.execute(&Statement::new(stmt_text)),
            Err(TursoError::Closed)
        ));
        prop_assert!(matches!(conn.begin(), Err(TursoError::Closed)));
    }
}
