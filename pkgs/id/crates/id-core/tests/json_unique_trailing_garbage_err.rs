//! Integration oracle verifying that trailing tokens after a valid JSON
//! document are rejected by `parse_json_without_duplicate_keys`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn trailing_tokens_after_json_value_fail() {
    assert!(parse_json_without_duplicate_keys(r#"{"a":1}{"b":2}"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"{"a":1} trailing"#).is_err());
}
