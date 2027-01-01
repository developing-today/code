//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — version `v`
//! validation and `request.args` JSON type discipline):
//! - `v` may be omitted or equal to `WANTS_VERSION` (`1`); `0`, `2`, `-1`, `1.0`, `"1"`, `true`,
//!   `null`, `[]`, and `{}` are rejected
//! - `request.args` defaults to `Value::Null` when omitted, accepts explicit `null` and JSON
//!   objects, and rejects numbers, strings, arrays, and booleans
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{WANTS_VERSION, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn version_field_is_optional_and_strictly_u64_one() -> TestResult {
    assert_eq!(WANTS_VERSION, 1);
    assert!(parse_wants("{}")?.requests.is_empty());
    assert!(parse_wants(r#"{"v": 1}"#)?.requests.is_empty());

    for bad_v in [
        r#"{"v": 0}"#,
        r#"{"v": 2}"#,
        r#"{"v": -1}"#,
        r#"{"v": 1.0}"#,
        r#"{"v": "1"}"#,
        r#"{"v": true}"#,
        r#"{"v": null}"#,
        r#"{"v": []}"#,
        r#"{"v": {}}"#,
    ] {
        assert!(
            parse_wants(bad_v).is_err(),
            "expected version error for {bad_v}"
        );
    }
    Ok(())
}

#[test]
fn request_args_accepts_absent_null_or_object_and_rejects_primitives_and_arrays() -> TestResult {
    let ok_doc = r#"{
        "v": 1,
        "requests": [
            {"id": "r0", "cap": "time.now"},
            {"id": "r1", "cap": "time.now", "args": null},
            {"id": "r2", "cap": "chat.say", "args": {"text": "hi"}}
        ]
    }"#;
    let wants = parse_wants(ok_doc)?;
    assert_eq!(wants.requests.len(), 3);
    assert_eq!(wants.requests[0].args, serde_json::Value::Null);
    assert_eq!(wants.requests[1].args, serde_json::Value::Null);
    assert_eq!(wants.requests[2].args, serde_json::json!({"text": "hi"}));

    for bad_args in [
        r#"{"requests":[{"id":"r0","cap":"time.now","args":42}]}"#,
        r#"{"requests":[{"id":"r0","cap":"time.now","args":"str"}]}"#,
        r#"{"requests":[{"id":"r0","cap":"time.now","args":[]}]}"#,
        r#"{"requests":[{"id":"r0","cap":"time.now","args":true}]}"#,
        r#"{"requests":[{"id":"r0","cap":"time.now","args":false}]}"#,
    ] {
        assert!(
            parse_wants(bad_args).is_err(),
            "expected args type error for {bad_args}"
        );
    }
    Ok(())
}
