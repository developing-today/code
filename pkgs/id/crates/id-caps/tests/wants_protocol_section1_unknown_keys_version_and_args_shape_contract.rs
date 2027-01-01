//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)`):
//! - Unknown top-level keys and unknown per-request keys are silently ignored
//! - `v` is optional and, when present, must be integer `WANTS_VERSION = 1` (`null`, `1.0`, `0`,
//!   `2`, `-1`, `"1"`, `true` are rejected)
//! - `requests` preserves exact input order, omitted `args` defaults to `Value::Null`, and
//!   non-object/non-null `args` (number, string, array, bool) are rejected
//! - Raw JSON whitespace inside `args` does not count against `MAX_ARGS_BYTES` (compact
//!   re-serialization is measured)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MAX_ARGS_BYTES, WANTS_VERSION, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn unknown_top_level_and_request_keys_are_ignored_and_order_preserved() -> TestResult {
    assert_eq!(WANTS_VERSION, 1);

    let doc = r#"{
        "future_top": { "nested": true },
        "requests": [
            { "id": "second-alpha", "cap": "time.now", "extra_req": 123 },
            { "id": "first-alpha", "cap": "random.u64", "args": null, "extra_flag": false }
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert_eq!(wants.requests.len(), 2);
    assert_eq!(wants.requests[0].id, "second-alpha");
    assert_eq!(wants.requests[0].args, serde_json::Value::Null);
    assert_eq!(wants.requests[1].id, "first-alpha");
    assert_eq!(wants.requests[1].args, serde_json::Value::Null);
    Ok(())
}

#[test]
fn version_field_rejects_null_floats_strings_and_non_one_integers() {
    for bad in [
        r#"{"v": null}"#,
        r#"{"v": 1.0}"#,
        r#"{"v": 0}"#,
        r#"{"v": 2}"#,
        r#"{"v": -1}"#,
        r#"{"v": "1"}"#,
        r#"{"v": true}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected error for {bad}");
    }
    assert!(parse_wants(r#"{"v": 1}"#).is_ok());
    assert!(parse_wants("{}").is_ok());
}

#[test]
fn request_args_rejects_primitives_and_arrays_and_measures_compact_bytes() -> TestResult {
    for bad_args in ["123", "\"hello\"", "[1,2]", "true", "false"] {
        let doc = format!(r#"{{"requests":[{{"id":"r0","cap":"time.now","args":{bad_args}}}]}}"#);
        assert!(
            parse_wants(&doc).is_err(),
            "expected non-object/non-null args {bad_args} to be rejected"
        );
    }

    // Pretty-printed whitespace pushes raw args slice well past MAX_ARGS_BYTES,
    // while compact re-serialized args (`{"k":"v"}`) is only 9 bytes.
    let spaces = " ".repeat(MAX_ARGS_BYTES + 128);
    let doc = format!(
        r#"{{"requests":[{{"id":"ws","cap":"chat.say","args":{{{spaces}"k":{spaces}"v"{spaces}}}}}]}}"#
    );
    let wants = parse_wants(&doc)?;
    assert_eq!(wants.requests.len(), 1);
    assert_eq!(wants.requests[0].args, serde_json::json!({"k": "v"}));
    Ok(())
}
