//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema` — `requests[].id`,
//! `requests[].args` object-or-null strictness, unknown-key ignore, and duplicate-key
//! rejection):
//! - `args` rejects numbers, strings, arrays, and booleans; omitted defaults to `null`
//! - `id` rejects empty strings, control characters, and duplicates; valid requests keep order
//! - Unknown top-level/per-request keys are ignored; duplicate JSON keys are rejected
//!
//! Refs #2341, #31813.

use id_caps::world_caps::parse_wants;

#[test]
fn parse_wants_request_args_id_and_key_rules_match_section_1() {
    for bad_args in ["123", "\"str\"", "[1,2]", "true"] {
        let doc = format!(r#"{{"requests":[{{"id":"r0","cap":"time.now","args":{bad_args}}}]}}"#);
        assert!(parse_wants(&doc).is_err());
    }

    assert!(parse_wants(r#"{"requests":[{"id":"","cap":"time.now"}]}"#).is_err());
    assert!(parse_wants(r#"{"requests":[{"id":"r\n0","cap":"time.now"}]}"#).is_err());
    assert!(
        parse_wants(
            r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"random.u64"}]}"#
        )
        .is_err()
    );
    assert!(parse_wants(r#"{"v":1,"v":1}"#).is_err());

    let parsed = parse_wants(
        r#"{"extra":true,"requests":[{"id":"b","cap":"time.now","unknown":1},{"id":"a","cap":"chat.say","args":{"text":"ok"}}]}"#,
    );
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.requests.len(), 2);
        assert_eq!(wants.requests[0].id, "b");
        assert!(wants.requests[0].args.is_null());
        assert_eq!(wants.requests[1].id, "a");
        assert!(wants.requests[1].args.is_object());
    }
}
