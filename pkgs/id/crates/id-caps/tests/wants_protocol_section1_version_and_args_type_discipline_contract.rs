//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — `v` version
//! field and `requests[].args` JSON value discipline):
//! - `WANTS_VERSION` equals `1`; omitting `v` or passing `"v": 1` succeeds, while `0`, `2`,
//!   `"1"`, `true`, or `null` are rejected
//! - `requests[].args` accepts absent, `null`, or a JSON object, and rejects numbers, strings,
//!   arrays, and booleans (#7929)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{WANTS_VERSION, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn parse_wants_enforces_version_field_discipline() -> TestResult {
    assert_eq!(WANTS_VERSION, 1);
    assert!(parse_wants("{}")?.requests.is_empty());
    assert!(parse_wants(r#"{"v": 1}"#)?.requests.is_empty());

    for bad in [
        r#"{"v": 0}"#,
        r#"{"v": 2}"#,
        r#"{"v": "1"}"#,
        r#"{"v": true}"#,
        r#"{"v": null}"#,
    ] {
        assert!(
            parse_wants(bad).is_err(),
            "expected version error for {bad}"
        );
    }
    Ok(())
}

#[test]
fn parse_wants_enforces_request_args_object_or_null_discipline() -> TestResult {
    let ok_doc = r#"{
        "v": 1,
        "requests": [
            {"id": "omitted", "cap": "time.now"},
            {"id": "null_args", "cap": "time.now", "args": null},
            {"id": "obj_args", "cap": "chat.say", "args": {"text": "hi"}}
        ]
    }"#;
    let wants = parse_wants(ok_doc)?;
    assert_eq!(wants.requests.len(), 3);
    assert!(wants.requests[0].args.is_null());
    assert!(wants.requests[1].args.is_null());
    assert!(wants.requests[2].args.is_object());

    for bad in [
        r#"{"requests": [{"id": "n", "cap": "time.now", "args": 42}]}"#,
        r#"{"requests": [{"id": "s", "cap": "time.now", "args": "hi"}]}"#,
        r#"{"requests": [{"id": "a", "cap": "time.now", "args": [1, 2]}]}"#,
        r#"{"requests": [{"id": "b", "cap": "time.now", "args": false}]}"#,
    ] {
        assert!(
            parse_wants(bad).is_err(),
            "expected args type error for {bad}"
        );
    }
    Ok(())
}
