//! Contract tests for `atlas_core::classify`.

use atlas_core::classify::{
    canonical_json, iso_now, sha256_hex, SchemaDoc, APPLY_FORMAT, CURRENT_SCHEMA_JSON,
    CURRENT_SCHEMA_VERSION, DEFAULT_WINDOW_DAYS, EMBED_ID_PREFIX, METHOD_SCHEMA_REVIEW,
    METHOD_SWEEP, METHOD_VERSION, RECORDS_DDL, RECORDS_TABLE, REVIEW_FORMAT, RUN_FORMAT,
};
use serde_json::json;

#[test]
fn classify_constants_and_embedded_schema_json() {
    assert_eq!(RUN_FORMAT, "atlas-classify-run/1");
    assert_eq!(REVIEW_FORMAT, "atlas-classify-schema-review/1");
    assert_eq!(APPLY_FORMAT, "atlas-classify-schema-apply/1");
    assert_eq!(RECORDS_TABLE, "classification_records");
    assert!(RECORDS_DDL.contains(RECORDS_TABLE));
    assert_eq!(METHOD_SWEEP, "remainder-sweep");
    assert_eq!(METHOD_SCHEMA_REVIEW, "schema-review");
    assert_eq!(METHOD_VERSION, "1");
    assert_eq!(CURRENT_SCHEMA_VERSION, 1);
    assert_eq!(DEFAULT_WINDOW_DAYS, 90);
    assert_eq!(EMBED_ID_PREFIX, "chunk:");

    let val: serde_json::Value =
        serde_json::from_str(CURRENT_SCHEMA_JSON).expect("CURRENT_SCHEMA_JSON must be valid JSON");
    let doc = SchemaDoc::parse(&val).expect("embedded schema must parse");
    assert_eq!(doc.content_hash().len(), 64);
}

#[test]
fn sha256_iso_now_and_canonical_json_helpers() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(iso_now(0), "1970-01-01T00:00:00Z");

    let a = canonical_json(&json!({"b": 1, "a": 2}));
    let b = canonical_json(&json!({"a": 2, "b": 1}));
    assert_eq!(a, b);
}
