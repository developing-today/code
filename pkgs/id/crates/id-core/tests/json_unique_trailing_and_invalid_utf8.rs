#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};

#[test]
fn trailing_characters_and_invalid_utf8_bytes_are_rejected() {
    assert!(parse_json_without_duplicate_keys(r#"{"a":1} {"b":2}"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"{"a":1}trailing"#).is_err());
    assert!(parse_json_without_duplicate_keys("").is_err());

    let bad_utf8: &[u8] = b"{\"k\":\"\xff\xfe\"}";
    assert!(from_slice_without_duplicate_keys::<serde_json::Value>(bad_utf8).is_err());
}
