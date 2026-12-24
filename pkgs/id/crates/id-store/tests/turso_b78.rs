//! Integration contract tests for `id_store::turso` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::turso::{
    HTTP_CONNECT_TIMEOUT, HTTP_TIMEOUT, HttpTransport, MAX_RESPONSE_BYTES, SCHEMA_STATEMENTS,
    STORE_TABLES, SqlValue, Statement, TENANT_STORE_FORMAT, TableKind,
};

#[test]
fn schema_catalog_and_constants_are_well_formed() {
    assert_eq!(TENANT_STORE_FORMAT, "id.tenant.store.v1");
    assert!(!SCHEMA_STATEMENTS.is_empty());
    assert!(!STORE_TABLES.is_empty());
    assert!(
        STORE_TABLES
            .iter()
            .any(|t| t.name == "events" && t.kind == TableKind::Single)
    );
    assert!(HTTP_CONNECT_TIMEOUT.as_secs() > 0);
    assert!(HTTP_TIMEOUT >= HTTP_CONNECT_TIMEOUT);
    assert_eq!(MAX_RESPONSE_BYTES, 16 * 1_024 * 1_024);
}

#[test]
fn statement_builders_and_http_transport_construction() {
    let s1 = Statement::new("SELECT 1");
    assert_eq!(s1.sql, "SELECT 1");
    assert!(s1.args.is_empty());

    let s2 = Statement::with_args(
        "SELECT ?1, ?2",
        vec![
            SqlValue::Integer(7),
            SqlValue::Text(String::from("ok")),
            SqlValue::Null,
        ],
    );
    assert_eq!(s2.args.len(), 3);
    assert_eq!(s2.args[0], SqlValue::Integer(7));

    let transport = HttpTransport::new(
        "https://tenant.turso.example",
        String::from("s3cr3t-value-xyz"),
    )
    .unwrap();
    // Debug output must not leak the bearer token.
    let dbg = format!("{transport:?}");
    assert!(!dbg.contains("s3cr3t-value-xyz"));
}
