//! Integration oracle verifying that `parse_json_without_duplicate_keys`
//! accepts scalars, arrays, and nested objects with distinct keys (including
//! identical key names in separate sibling objects).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn distinct_keys_and_sibling_reuse_parse_cleanly() {
    let text = r#"{"ok":true,"n":42,"neg":-7,"none":null,"items":[{"k":"a"},{"k":"b"}]}"#;
    let value = parse_json_without_duplicate_keys(text).expect("parse valid JSON");

    assert_eq!(value["ok"], serde_json::Value::Bool(true));
    assert_eq!(value["n"], serde_json::json!(42));
    assert_eq!(value["neg"], serde_json::json!(-7));
    assert_eq!(value["none"], serde_json::Value::Null);
    assert_eq!(value["items"][0]["k"], serde_json::json!("a"));
    assert_eq!(value["items"][1]["k"], serde_json::json!("b"));
}
