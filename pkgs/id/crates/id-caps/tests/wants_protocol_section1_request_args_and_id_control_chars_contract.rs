//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — request `args`
//! shape enforcement per #7929 and request `id` control-character rejection):
//! - Absent `args` defaults to `serde_json::Value::Null`; explicit `null` and JSON objects pass
//! - Non-object `args` (number, string, array, boolean) fail
//! - Request `id` values containing control characters (`\n`, `\r`, `\t`, `\u0000`) fail
//!
//! Refs #2341, #31813.

use id_caps::world_caps::parse_wants;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn parse_wants_accepts_absent_null_and_object_args() -> TestResult {
    let doc = r#"{
        "v": 1,
        "requests": [
            {"id": "r1", "cap": "time.now"},
            {"id": "r2", "cap": "time.now", "args": null},
            {"id": "r3", "cap": "kv.get", "args": {"key": "k"}}
        ]
    }"#;
    let parsed = parse_wants(doc)?;
    assert_eq!(parsed.requests.len(), 3);
    assert!(parsed.requests[0].args.is_null());
    assert!(parsed.requests[1].args.is_null());
    assert!(parsed.requests[2].args.is_object());
    Ok(())
}

#[test]
fn parse_wants_rejects_non_object_args_and_control_char_request_ids() {
    for bad in [
        r#"{"requests": [{"id": "r1", "cap": "kv.get", "args": 42}]}"#,
        r#"{"requests": [{"id": "r1", "cap": "kv.get", "args": "str"}]}"#,
        r#"{"requests": [{"id": "r1", "cap": "kv.get", "args": [1, 2]}]}"#,
        r#"{"requests": [{"id": "r1", "cap": "kv.get", "args": true}]}"#,
        r#"{"requests": [{"id": "bad\nid", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "bad\tid", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "bad\u0000id", "cap": "time.now"}]}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected error for {bad}");
    }
}
