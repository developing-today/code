#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::turso::{arg_json, parse_rows, pipeline_body};
use serde_json::json;

#[test]
fn turso_arg_json_pipeline_body_and_parse_rows() {
    assert_eq!(arg_json(&json!(null))["type"], "null");
    assert_eq!(arg_json(&json!(42))["type"], "integer");
    assert_eq!(arg_json(&json!("hello"))["type"], "text");

    let body = pipeline_body("SELECT ?1", &[json!("abc")]);
    assert!(body["requests"].is_array());

    assert!(parse_rows(&json!({})).is_err());
}
