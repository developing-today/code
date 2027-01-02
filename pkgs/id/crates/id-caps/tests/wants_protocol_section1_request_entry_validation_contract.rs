//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema` — `parse_wants` request entry
//! validation rules):
//! - `id` and `cap` must be non-empty strings up to `MAX_NAME_BYTES`; `id` forbids control chars
//! - Duplicate request `id`s are rejected
//! - `args` may be omitted, `null`, or a JSON object; number/string/array/bool are rejected (#7929)
//! - Serialized `args` byte length must not exceed `MAX_ARGS_BYTES`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MAX_ARGS_BYTES, MAX_NAME_BYTES, parse_wants};

#[test]
fn parse_wants_request_id_and_cap_validation_rules() {
    assert!(parse_wants(r#"{"requests":[{"id":"r1","cap":"time.now"}]}"#).is_ok());
    assert!(parse_wants(r#"{"requests":[{"id":"r1","cap":"time.now","args":null}]}"#).is_ok());
    assert!(parse_wants(r#"{"requests":[{"id":"r1","cap":"time.now","args":{}}]}"#).is_ok());

    let too_long_id = "a".repeat(MAX_NAME_BYTES + 1);
    let too_long_cap = "c".repeat(MAX_NAME_BYTES + 1);
    let bad_docs = [
        r#"{"requests":[{"cap":"time.now"}]}"#.to_owned(),
        r#"{"requests":[{"id":"r1"}]}"#.to_owned(),
        r#"{"requests":[{"id":"","cap":"time.now"}]}"#.to_owned(),
        r#"{"requests":[{"id":"r1","cap":""}]}"#.to_owned(),
        r#"{"requests":[{"id":"r\n1","cap":"time.now"}]}"#.to_owned(),
        format!(r#"{{"requests":[{{"id":"{too_long_id}","cap":"time.now"}}]}}"#),
        format!(r#"{{"requests":[{{"id":"r1","cap":"{too_long_cap}"}}]}}"#),
        r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"time.now"}]}"#.to_owned(),
    ];
    for doc in &bad_docs {
        assert!(parse_wants(doc).is_err(), "expected error for {doc}");
    }
}

#[test]
fn parse_wants_request_args_must_be_object_or_null_and_within_max_args_bytes() {
    for bad in [
        r#"{"requests":[{"id":"r1","cap":"time.now","args":1}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":"str"}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":[]}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":true}]}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected error for {bad}");
    }

    let oversized_value = "x".repeat(MAX_ARGS_BYTES);
    let oversized_doc = format!(
        r#"{{"requests":[{{"id":"r1","cap":"time.now","args":{{"v":"{oversized_value}"}}}}]}}"#
    );
    assert!(parse_wants(&oversized_doc).is_err());
}
