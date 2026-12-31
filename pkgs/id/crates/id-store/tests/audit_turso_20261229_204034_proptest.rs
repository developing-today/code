//! Property-based audit tests for `id_store::turso`.
//!
//! Validates `HttpTransport` URL validation and `Debug` token redaction,
//! `Connection` pipeline JSON wire codec (`SqlValue` round-trips, non-finite
//! float rejection, baton propagation, transaction state machine, closed
//! guards, and protocol/SQL error decoding), and `TenantStore` table-kind
//! guards, format verification, and `scan`/`scan_prefix` range and limit
//! query generation.

use std::collections::VecDeque;
use std::ops::Bound;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use id_store::turso::{
    Connection, HttpTransport, PipelineTransport, STORE_TABLES, SqlValue, Statement,
    TENANT_STORE_FORMAT, TableKind, TenantStore, TursoError,
};
use proptest::prelude::*;
use serde_json::{Value as Json, json};

fn map_turso_err(err: TursoError) -> TestCaseError {
    TestCaseError::fail(format!("unexpected TursoError: {err:?}"))
}

#[derive(Debug, Clone)]
struct ScriptedTransport {
    requests: Arc<Mutex<Vec<Json>>>,
    responses: Arc<Mutex<VecDeque<Result<Vec<u8>, String>>>>,
}

impl ScriptedTransport {
    fn new(responses: Vec<Result<Vec<u8>, String>>) -> Self {
        Self {
            requests: Arc::new(Mutex::new(Vec::new())),
            responses: Arc::new(Mutex::new(VecDeque::from(responses))),
        }
    }

    fn recorded_requests(&self) -> Result<Vec<Json>, TestCaseError> {
        let guard = self
            .requests
            .lock()
            .map_err(|_| TestCaseError::fail("request mutex poisoned"))?;
        Ok(guard.clone())
    }
}

impl PipelineTransport for ScriptedTransport {
    fn pipeline(&self, body: &[u8]) -> Result<Vec<u8>, TursoError> {
        let parsed: Json = serde_json::from_slice(body)
            .map_err(|err| TursoError::Protocol(format!("invalid request JSON: {err}")))?;
        if let Ok(mut guard) = self.requests.lock() {
            guard.push(parsed);
        }
        let next = self
            .responses
            .lock()
            .map_err(|_| TursoError::Transport("response mutex poisoned".to_owned()))?
            .pop_front()
            .ok_or_else(|| TursoError::Transport("no scripted response left".to_owned()))?;
        next.map_err(TursoError::Transport)
    }
}

fn ok_execute_json(cols: &[&str], rows: Vec<Vec<Json>>, affected_rows: u64) -> Json {
    let cols_json = cols
        .iter()
        .map(|name| json!({"name": name}))
        .collect::<Vec<_>>();
    json!({
        "type": "ok",
        "response": {
            "type": "execute",
            "result": {
                "cols": cols_json,
                "rows": rows,
                "affected_row_count": affected_rows,
                "last_insert_rowid": null,
            }
        }
    })
}

fn pipeline_response_bytes(baton: Option<&str>, results: Vec<Json>) -> Result<Vec<u8>, TestCaseError> {
    let payload = match baton {
        Some(token) => json!({"baton": token, "results": results}),
        None => json!({"baton": null, "results": results}),
    };
    serde_json::to_vec(&payload)
        .map_err(|err| TestCaseError::fail(format!("failed to encode response: {err}")))
}

fn blob_json(bytes: &[u8]) -> Json {
    json!({
        "type": "blob",
        "value": base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

fn open_store_responses(format_bytes: Option<&[u8]>) -> Result<Vec<Result<Vec<u8>, String>>, TestCaseError> {
    let ddl_resp = pipeline_response_bytes(
        Some("baton-open-1"),
        vec![
            ok_execute_json(&[], vec![], 0),
            ok_execute_json(&[], vec![], 0),
            ok_execute_json(&[], vec![], 0),
        ],
    )?;
    let meta_rows = match format_bytes {
        Some(bytes) => vec![vec![blob_json(bytes)]],
        None => vec![],
    };
    let meta_get_resp = pipeline_response_bytes(
        Some("baton-open-2"),
        vec![ok_execute_json(&["value"], meta_rows, 0)],
    )?;
    let mut responses = vec![Ok(ddl_resp), Ok(meta_get_resp)];
    if format_bytes.is_none() {
        let meta_put_resp = pipeline_response_bytes(
            Some("baton-open-3"),
            vec![ok_execute_json(&[], vec![], 1)],
        )?;
        responses.push(Ok(meta_put_resp));
    }
    Ok(responses)
}

fn reference_prefix_successor(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut next = prefix.to_vec();
    while let Some(last) = next.last_mut() {
        if *last == u8::MAX {
            next.pop();
        } else {
            *last += 1;
            return Some(next);
        }
    }
    None
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn http_transport_validates_urls_and_redacts_token_in_debug(
        host in "[a-z][a-z0-9-]{0,12}\\.[a-z]{2,6}",
        token in "[A-Za-z0-9_-]{8,32}",
        bad_scheme in prop_oneof![Just("ftp"), Just("ws"), Just("wss"), Just("file")],
        whitespace in prop_oneof![Just(" "), Just("\t"), Just("\n")],
    ) {
        let https_url = format!("https://{host}");
        let libsql_url = format!("libsql://{host}/");
        let t_https = HttpTransport::new(&https_url, token.clone()).map_err(map_turso_err)?;
        let t_libsql = HttpTransport::with_limits(
            &libsql_url,
            token.clone(),
            Duration::from_secs(1),
            1024,
        )
        .map_err(map_turso_err)?;

        let dbg_https = format!("{t_https:?}");
        let dbg_libsql = format!("{t_libsql:?}");
        prop_assert!(!dbg_https.contains(&token));
        prop_assert!(!dbg_libsql.contains(&token));
        prop_assert!(dbg_https.contains("<redacted>"));
        prop_assert!(dbg_libsql.contains("<redacted>"));
        let pipeline_url = format!("https://{host}/v2/pipeline");
        prop_assert!(dbg_libsql.contains(&pipeline_url));

        // Loopback HTTP is accepted; non-loopback HTTP is rejected.
        prop_assert!(HttpTransport::new("http://localhost:8080", token.clone()).is_ok());
        prop_assert!(HttpTransport::new("http://127.0.0.1:8080", token.clone()).is_ok());
        prop_assert!(HttpTransport::new("http://[::1]:8080", token.clone()).is_ok());
        let http_url = format!("http://{host}");
        prop_assert!(matches!(
            HttpTransport::new(&http_url, token.clone()),
            Err(TursoError::Transport(_))
        ), "expected Transport");

        // Unsupported schemes, empty URLs, missing host, and whitespace are rejected.
        let bad_scheme_url = format!("{bad_scheme}://{host}");
        prop_assert!(matches!(
            HttpTransport::new(&bad_scheme_url, token.clone()),
            Err(TursoError::Transport(_))
        ), "expected Transport");
        prop_assert!(matches!(
            HttpTransport::new("", token.clone()),
            Err(TursoError::Transport(_))
        ), "expected Transport");
        prop_assert!(matches!(
            HttpTransport::new("https://", token.clone()),
            Err(TursoError::Transport(_))
        ), "expected Transport");
        let whitespace_url = format!("https://{host}{whitespace}path");
        prop_assert!(matches!(
            HttpTransport::new(&whitespace_url, token),
            Err(TursoError::Transport(_))
        ), "expected Transport");
    }

    #[test]
    fn connection_encodes_sql_values_propagates_baton_and_rejects_non_finite_floats(
        int_val in any::<i64>(),
        text_val in "[a-zA-Z0-9 _-]{0,32}",
        blob_val in proptest::collection::vec(any::<u8>(), 0..=48),
        baton1 in "[a-z0-9]{4,16}",
        baton2 in "[a-z0-9]{4,16}",
    ) {
        let int_str = format!("{int_val}");
        let resp1 = pipeline_response_bytes(
            Some(&baton1),
            vec![ok_execute_json(
                &["c_null", "c_int", "c_text", "c_blob"],
                vec![vec![
                    json!({"type": "null"}),
                    json!({"type": "integer", "value": int_str}),
                    json!({"type": "text", "value": text_val}),
                    blob_json(&blob_val),
                ]],
                1,
            )],
        )?;
        let resp2 = pipeline_response_bytes(
            Some(&baton2),
            vec![ok_execute_json(&[], vec![], 0)],
        )?;

        let transport = ScriptedTransport::new(vec![Ok(resp1), Ok(resp2)]);
        let mut conn = Connection::new(transport.clone());

        // Non-finite floats fail at encode time before any transport call.
        for bad_float in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let err = conn.execute(&Statement::with_args(
                "SELECT ?",
                vec![SqlValue::Float(bad_float)],
            ));
            prop_assert!(matches!(err, Err(TursoError::Protocol(_))), "expected Protocol");
        }
        prop_assert!(transport.recorded_requests()?.is_empty());

        let stmt = Statement::with_args(
            "SELECT ?, ?, ?, ?",
            vec![
                SqlValue::Null,
                SqlValue::Integer(int_val),
                SqlValue::Text(text_val.clone()),
                SqlValue::Blob(blob_val.clone()),
            ],
        );
        let res = conn.execute(&stmt).map_err(map_turso_err)?;
        prop_assert_eq!(res.columns, vec!["c_null".to_owned(), "c_int".to_owned(), "c_text".to_owned(), "c_blob".to_owned()]);
        prop_assert_eq!(
            res.rows,
            vec![vec![
                SqlValue::Null,
                SqlValue::Integer(int_val),
                SqlValue::Text(text_val),
                SqlValue::Blob(blob_val),
            ]]
        );
        prop_assert_eq!(res.affected_rows, 1);

        // Second call must carry baton1 from the first response.
        let _second = conn
            .execute(&Statement::new("SELECT 1"))
            .map_err(map_turso_err)?;
        let recorded = transport.recorded_requests()?;
        prop_assert_eq!(recorded.len(), 2);
        prop_assert!(recorded[0].get("baton").is_none());
        prop_assert_eq!(
            recorded[1].get("baton").and_then(Json::as_str),
            Some(baton1.as_str())
        );
    }

    #[test]
    fn connection_enforces_transaction_lifecycle_and_closed_guards(
        use_commit in any::<bool>(),
    ) {
        let ok_resp = pipeline_response_bytes(
            Some("b-tx"),
            vec![ok_execute_json(&[], vec![], 0)],
        )?;
        let close_resp = pipeline_response_bytes(
            None,
            vec![json!({"type": "ok", "response": {"type": "close"}})],
        )?;
        let transport = ScriptedTransport::new(vec![
            Ok(ok_resp.clone()),
            Ok(ok_resp),
            Ok(close_resp),
        ]);
        let mut conn = Connection::new(transport);

        prop_assert!(!conn.in_transaction());
        prop_assert!(matches!(conn.commit(), Err(TursoError::Transaction(_))), "expected Transaction");
        prop_assert!(matches!(conn.rollback(), Err(TursoError::Transaction(_))), "expected Transaction");

        conn.begin().map_err(map_turso_err)?;
        prop_assert!(conn.in_transaction());
        prop_assert!(matches!(conn.begin(), Err(TursoError::Transaction(_))), "expected Transaction");

        if use_commit {
            conn.commit().map_err(map_turso_err)?;
        } else {
            conn.rollback().map_err(map_turso_err)?;
        }
        prop_assert!(!conn.in_transaction());

        conn.close().map_err(map_turso_err)?;
        prop_assert!(matches!(conn.close(), Err(TursoError::Closed)), "expected Closed");
        prop_assert!(matches!(
            conn.execute(&Statement::new("SELECT 1")),
            Err(TursoError::Closed)
        ), "expected Closed");
    }

    #[test]
    fn connection_decodes_sql_and_protocol_error_envelopes(
        msg in "[a-zA-Z0-9 _:-]{1,32}",
        code in prop::option::of("[A-Z_]{3,16}"),
    ) {
        let err_obj = match &code {
            Some(c) => json!({"message": msg, "code": c}),
            None => json!({"message": msg}),
        };
        let sql_err_resp = pipeline_response_bytes(
            Some("b-err"),
            vec![json!({"type": "error", "error": err_obj})],
        )?;
        let malformed_json = b"{not-json".to_vec();
        let bad_baton = serde_json::to_vec(&json!({"baton": 42, "results": []}))
            .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;

        let transport = ScriptedTransport::new(vec![
            Ok(sql_err_resp),
            Ok(malformed_json),
            Ok(bad_baton),
        ]);
        let mut conn = Connection::new(transport);

        let err1 = conn.execute(&Statement::new("BAD SQL"));
        match err1 {
            Err(TursoError::Sql {
                message,
                code: got_code,
            }) => {
                prop_assert_eq!(message, msg);
                prop_assert_eq!(got_code, code);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected TursoError::Sql, got {other:?}"
                )));
            }
        }
        prop_assert!(matches!(
            conn.execute(&Statement::new("SELECT 1")),
            Err(TursoError::Protocol(_))
        ), "expected Protocol");
        prop_assert!(matches!(
            conn.execute(&Statement::new("SELECT 1")),
            Err(TursoError::Protocol(_))
        ), "expected Protocol");
    }

    #[test]
    fn tenant_store_rejects_mismatched_format_and_enforces_table_kinds(
        bad_format in "[a-z0-9.]{1,24}".prop_filter(
            "exclude valid format string",
            |s| s != TENANT_STORE_FORMAT,
        ),
        unknown_table in "[a-z_]{1,20}".prop_filter(
            "exclude known STORE_TABLES",
            |name| !STORE_TABLES.iter().any(|t| t.name == name.as_str()),
        ),
        table_idx in 0usize..STORE_TABLES.len(),
    ) {
        // Format mismatch on open must fail with TursoError::Format.
        let bad_open_transport = ScriptedTransport::new(open_store_responses(Some(bad_format.as_bytes()))?);
        let opened = TenantStore::open(bad_open_transport);
        prop_assert!(matches!(opened, Err(TursoError::Format(_))), "expected Format");

        // Valid open with existing matching format.
        let transport = ScriptedTransport::new(open_store_responses(Some(TENANT_STORE_FORMAT.as_bytes()))?);
        let mut store = TenantStore::open(transport.clone()).map_err(map_turso_err)?;
        let reqs_after_open = transport.recorded_requests()?.len();

        // Unknown table rejected before issuing any transport call.
        prop_assert!(matches!(
            store.get(&unknown_table, b"k"),
            Err(TursoError::UnknownTable(_))
        ), "expected UnknownTable");
        prop_assert!(matches!(
            store.multi_values(&unknown_table, b"k"),
            Err(TursoError::UnknownTable(_))
        ), "expected UnknownTable");

        // WrongKind rejected before issuing any transport call.
        let entry = STORE_TABLES[table_idx];
        match entry.kind {
            TableKind::Single => {
                prop_assert!(matches!(
                    store.multi_values(entry.name, b"k"),
                    Err(TursoError::WrongKind {
                        wanted: TableKind::Multi,
                        actual: TableKind::Single,
                        ..
                    })
                ), "expected WrongKind");
                prop_assert!(matches!(
                    store.multi_put(entry.name, b"k", b"v"),
                    Err(TursoError::WrongKind { .. })
                ), "expected WrongKind");
                prop_assert!(matches!(
                    store.multi_remove(entry.name, b"k", b"v"),
                    Err(TursoError::WrongKind { .. })
                ), "expected WrongKind");
            }
            TableKind::Multi => {
                prop_assert!(matches!(
                    store.get(entry.name, b"k"),
                    Err(TursoError::WrongKind {
                        wanted: TableKind::Single,
                        actual: TableKind::Multi,
                        ..
                    })
                ), "expected WrongKind");
                prop_assert!(matches!(
                    store.put(entry.name, b"k", b"v"),
                    Err(TursoError::WrongKind { .. })
                ), "expected WrongKind");
                prop_assert!(matches!(
                    store.remove(entry.name, b"k"),
                    Err(TursoError::WrongKind { .. })
                ), "expected WrongKind");
                prop_assert!(matches!(
                    store.scan(entry.name, .., 10),
                    Err(TursoError::WrongKind { .. })
                ), "expected WrongKind");
                prop_assert!(matches!(
                    store.scan_prefix(entry.name, b"p", 10),
                    Err(TursoError::WrongKind { .. })
                ), "expected WrongKind");
            }
        }
        // None of the rejected table validations should have sent a pipeline request.
        prop_assert_eq!(transport.recorded_requests()?.len(), reqs_after_open);
    }

    #[test]
    fn tenant_store_scan_prefix_and_range_emit_exact_bounds_and_saturating_limit(
        prefix in proptest::collection::vec(prop_oneof![Just(0x00u8), Just(0x7fu8), Just(0xfeu8), Just(0xffu8)], 0..=6),
        use_max_limit in any::<bool>(),
        small_limit in 0usize..=100,
    ) {
        let mut responses = open_store_responses(Some(TENANT_STORE_FORMAT.as_bytes()))?;
        let scan_resp = pipeline_response_bytes(
            Some("baton-scan"),
            vec![ok_execute_json(&["key", "value"], vec![], 0)],
        )?;
        responses.push(Ok(scan_resp.clone()));
        responses.push(Ok(scan_resp));

        let transport = ScriptedTransport::new(responses);
        let mut store = TenantStore::open(transport.clone()).map_err(map_turso_err)?;

        let limit = if use_max_limit { usize::MAX } else { small_limit };
        let rows = store
            .scan_prefix("events", &prefix, limit)
            .map_err(map_turso_err)?;
        prop_assert!(rows.is_empty());

        // Also exercise excluded start + included end range bounds.
        let _rows2 = store
            .scan(
                "events",
                (Bound::Excluded(vec![1u8]), Bound::Included(vec![9u8])),
                limit,
            )
            .map_err(map_turso_err)?;

        let recorded = transport.recorded_requests()?;
        let prefix_req = &recorded[recorded.len() - 2]["requests"][0]["stmt"];
        let prefix_sql = prefix_req["sql"].as_str().unwrap_or_default();
        let prefix_args = prefix_req["args"]
            .as_array()
            .ok_or_else(|| TestCaseError::fail("missing args array"))?;

        let expected_limit_str = format!("{}", i64::try_from(limit).unwrap_or(i64::MAX));
        match reference_prefix_successor(&prefix) {
            Some(succ) => {
                prop_assert!(prefix_sql.contains("AND key >= ? AND key < ?"));
                prop_assert_eq!(prefix_args.len(), 4);
                prop_assert_eq!(&prefix_args[1], &blob_json(&prefix));
                prop_assert_eq!(&prefix_args[2], &blob_json(&succ));
                prop_assert_eq!(
                    prefix_args[3].get("value").and_then(Json::as_str),
                    Some(expected_limit_str.as_str())
                );
            }
            None => {
                prop_assert!(prefix_sql.contains("AND key >= ?"));
                prop_assert!(!prefix_sql.contains("AND key < ?"));
                prop_assert_eq!(prefix_args.len(), 3);
                prop_assert_eq!(&prefix_args[1], &blob_json(&prefix));
                prop_assert_eq!(
                    prefix_args[2].get("value").and_then(Json::as_str),
                    Some(expected_limit_str.as_str())
                );
            }
        }

        let range_req = &recorded[recorded.len() - 1]["requests"][0]["stmt"];
        let range_sql = range_req["sql"].as_str().unwrap_or_default();
        prop_assert!(range_sql.contains("AND key > ? AND key <= ?"));
    }
}
