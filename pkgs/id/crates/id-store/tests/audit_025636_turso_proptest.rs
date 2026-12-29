//! Property-based tests for `id_store::turso` (`HttpTransport` URL validation
//! and credential redaction, `Connection` transaction/close state machine,
//! `STORE_TABLES` registry invariants, and `SqlValue` pipeline round-trip).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use id_store::turso::{
    Connection, HttpTransport, PipelineTransport, STORE_TABLES, SqlValue, Statement,
    TENANT_STORE_FORMAT, TursoError,
};
use proptest::prelude::*;
use serde_json::{Value as Json, json};

#[derive(Debug, Default)]
struct StubTransport {
    requests: Arc<Mutex<Vec<String>>>,
}

impl PipelineTransport for StubTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let Ok(text) = std::str::from_utf8(body) else {
            return Err(TursoError::Protocol("non-utf8 request".to_owned()));
        };
        if let Ok(mut guard) = self.requests.lock() {
            guard.push(text.to_owned());
        }
        let Ok(parsed) = serde_json::from_str::<Json>(text) else {
            return Err(TursoError::Protocol("invalid json request".to_owned()));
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
                results.push(json!({
                    "type": "ok",
                    "response": { "type": "close" }
                }));
            } else {
                // Echo back the bound args as a single row so callers can verify
                // SqlValue encoding/decoding round-trips faithfully.
                let args = req
                    .get("stmt")
                    .and_then(|s| s.get("args"))
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
                let cols: Vec<Json> = (0..args.len())
                    .map(|i| json!({"name": format!("c{i}")}))
                    .collect();
                let rows = if args.is_empty() {
                    Vec::new()
                } else {
                    vec![Json::Array(args)]
                };
                results.push(json!({
                    "type": "ok",
                    "response": {
                        "type": "execute",
                        "result": {
                            "cols": cols,
                            "rows": rows,
                            "affected_row_count": 0,
                            "last_insert_rowid": null
                        }
                    }
                }));
            }
        }

        let response = json!({
            "baton": "stub-baton-1",
            "base_url": null,
            "results": results
        });
        serde_json::to_vec(&response).map_err(|e| TursoError::Protocol(e.to_string()))
    }
}

#[derive(Debug, Clone, Copy)]
enum ConnOp {
    Begin,
    Commit,
    Rollback,
    Execute,
    Close,
}

fn arb_conn_op() -> impl Strategy<Value = ConnOp> {
    prop_oneof![
        Just(ConnOp::Begin),
        Just(ConnOp::Commit),
        Just(ConnOp::Rollback),
        Just(ConnOp::Execute),
        Just(ConnOp::Close),
    ]
}

fn arb_sql_value() -> impl Strategy<Value = SqlValue> {
    prop_oneof![
        Just(SqlValue::Null),
        any::<i64>().prop_map(SqlValue::Integer),
        (-1e6_f64..1e6_f64)
            .prop_filter("finite float", |f| f.is_finite())
            .prop_map(SqlValue::Float),
        "[a-zA-Z0-9 _-]{0,24}".prop_map(SqlValue::Text),
        proptest::collection::vec(any::<u8>(), 0..=24).prop_map(SqlValue::Blob),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `HttpTransport::new` must accept `https://`, `libsql://`, and loopback
    /// `http://` URLs while always redacting the bearer token in `Debug`, and
    /// must reject plaintext non-loopback `http://` and unsupported schemes.
    #[test]
    fn prop_http_transport_url_validation_and_token_redaction(
        host in "[a-z][a-z0-9]{1,10}\\.[a-z]{2,5}",
        port in 1024_u16..=65000,
        token in "tok_[a-zA-Z0-9]{8,24}",
    ) {
        let https_url = format!("https://{host}");
        let libsql_url = format!("libsql://{host}");
        let loopback_url = format!("http://127.0.0.1:{port}");
        let plaintext_remote = format!("http://{host}");
        let bad_scheme = format!("ftp://{host}");
        let ws_url = format!("https://{host}/a b");

        let Ok(t_https) = HttpTransport::new(&https_url, token.clone()) else {
            return Err(TestCaseError::fail("https URL should be accepted"));
        };
        let Ok(t_libsql) = HttpTransport::new(&libsql_url, token.clone()) else {
            return Err(TestCaseError::fail("libsql URL should be accepted"));
        };
        let Ok(t_loopback) = HttpTransport::new(&loopback_url, token.clone()) else {
            return Err(TestCaseError::fail("loopback http URL should be accepted"));
        };

        for transport in [&t_https, &t_libsql, &t_loopback] {
            let dbg = format!("{transport:?}");
            prop_assert!(!dbg.contains(&token));
            prop_assert!(dbg.contains("<redacted>"));
        }

        prop_assert!(matches!(
            HttpTransport::new(&plaintext_remote, token.clone()),
            Err(TursoError::Transport(_))
        ));
        prop_assert!(matches!(
            HttpTransport::new(&bad_scheme, token.clone()),
            Err(TursoError::Transport(_))
        ));
        prop_assert!(matches!(
            HttpTransport::new(&ws_url, token.clone()),
            Err(TursoError::Transport(_))
        ));
        prop_assert!(matches!(
            HttpTransport::new("", token),
            Err(TursoError::Transport(_))
        ));
    }

    /// `Connection` must enforce exact transaction and close state transitions
    /// across arbitrary operation sequences.
    #[test]
    fn prop_connection_transaction_and_close_state_machine(
        ops in proptest::collection::vec(arb_conn_op(), 1..=30),
    ) {
        let transport = StubTransport::default();
        let mut conn = Connection::new(transport);
        let mut in_tx = false;
        let mut closed = false;

        for op in ops {
            prop_assert_eq!(conn.in_transaction(), in_tx);
            match op {
                ConnOp::Begin => {
                    let res = conn.begin();
                    if closed {
                        // Local transaction check runs before transport when in_tx;
                        // when !in_tx, execute() returns Closed.
                        prop_assert!(res.is_err());
                    } else if in_tx {
                        prop_assert!(matches!(res, Err(TursoError::Transaction(_))));
                    } else {
                        prop_assert!(res.is_ok());
                        in_tx = true;
                    }
                }
                ConnOp::Commit => {
                    let res = conn.commit();
                    if !in_tx {
                        prop_assert!(matches!(res, Err(TursoError::Transaction(_))));
                    } else if closed {
                        prop_assert!(matches!(res, Err(TursoError::Closed)));
                    } else {
                        prop_assert!(res.is_ok());
                        in_tx = false;
                    }
                }
                ConnOp::Rollback => {
                    let res = conn.rollback();
                    if !in_tx {
                        prop_assert!(matches!(res, Err(TursoError::Transaction(_))));
                    } else if closed {
                        prop_assert!(matches!(res, Err(TursoError::Closed)));
                    } else {
                        prop_assert!(res.is_ok());
                        in_tx = false;
                    }
                }
                ConnOp::Execute => {
                    let res = conn.execute(&Statement::new("SELECT 1"));
                    if closed {
                        prop_assert!(matches!(res, Err(TursoError::Closed)));
                    } else {
                        prop_assert!(res.is_ok());
                    }
                }
                ConnOp::Close => {
                    let res = conn.close();
                    if closed {
                        prop_assert!(matches!(res, Err(TursoError::Closed)));
                    } else {
                        prop_assert!(res.is_ok());
                        closed = true;
                    }
                }
            }
        }
    }

    /// Arbitrary `SqlValue` arguments must round-trip cleanly through
    /// `Connection::execute` JSON pipeline serialization and deserialization.
    #[test]
    fn prop_sql_value_pipeline_roundtrip(
        args in proptest::collection::vec(arb_sql_value(), 1..=8),
    ) {
        let mut conn = Connection::new(StubTransport::default());
        let Ok(res) = conn.execute(&Statement::with_args("SELECT ?", args.clone())) else {
            return Err(TestCaseError::fail("stub execute failed"));
        };
        prop_assert_eq!(res.rows.len(), 1);
        let returned = &res.rows[0];
        prop_assert_eq!(returned.len(), args.len());
        for (got, want) in returned.iter().zip(args.iter()) {
            match (got, want) {
                (SqlValue::Float(a), SqlValue::Float(b)) => {
                    prop_assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0));
                }
                _ => prop_assert_eq!(got, want),
            }
        }
    }
}

#[test]
fn store_tables_registry_has_unique_non_empty_names_and_format_version() {
    assert_eq!(TENANT_STORE_FORMAT, "id.tenant.store.v1");
    assert_eq!(STORE_TABLES.len(), 19);
    let mut seen = BTreeSet::new();
    for table in STORE_TABLES {
        assert!(!table.name.is_empty());
        assert!(seen.insert(table.name));
    }
}
