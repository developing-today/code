//! Integration oracle verifying that a duplicate key inside a deeply nested
//! JSON object is refused and named in the error.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn deeply_nested_duplicate_key_is_refused_by_name() {
    let err = parse_json_without_duplicate_keys(r#"{"a":{"b":{"limit":1,"limit":99}}}"#)
        .expect_err("nested duplicate key must fail");
    let msg = err.to_string();
    assert!(msg.contains("duplicate JSON object key"), "{msg}");
    assert!(msg.contains("limit"), "{msg}");
}
