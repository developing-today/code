//! Integration oracle verifying that a top-level duplicate object key is
//! refused and the error names the repeated key.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn top_level_duplicate_key_is_refused_by_name() {
    let err = parse_json_without_duplicate_keys(r#"{"role":"user","role":"admin"}"#)
        .expect_err("duplicate top-level key must fail");
    let msg = err.to_string();
    assert!(msg.contains("duplicate JSON object key"), "{msg}");
    assert!(msg.contains("role"), "{msg}");
}
