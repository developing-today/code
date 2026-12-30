//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — duplicate JSON
//! keys, duplicate `request.id`, control characters in `request.id`, and `subscribe` set
//! deduplication):
//! - Duplicate JSON keys at top level or inside request objects are rejected
//! - Duplicate `request.id` entries in `requests` are rejected
//! - Control characters (`\n`, `\t`, `\r`, `\u0000`, `\u007f`) in `request.id` are rejected
//! - Duplicate entries in `subscribe` are deduplicated into `Wants.subscribe`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::parse_wants;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn parse_wants_rejects_duplicate_json_keys_and_duplicate_request_ids() {
    for bad in [
        r#"{"v": 1, "v": 1}"#,
        r#"{"requests": [{"id": "a", "id": "b", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "dup", "cap": "time.now"}, {"id": "dup", "cap": "chat.say"}]}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected error for {bad}");
    }
}

#[test]
fn parse_wants_rejects_control_chars_in_request_id_and_deduplicates_subscribe() -> TestResult {
    for bad_id in [
        r#"{"requests": [{"id": "a\nb", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "a\tb", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "a\rb", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "a\u0000b", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "a\u007fb", "cap": "time.now"}]}"#,
    ] {
        assert!(
            parse_wants(bad_id).is_err(),
            "expected control-char error for {bad_id}"
        );
    }

    let wants = parse_wants(r#"{"v": 1, "subscribe": ["players", "players", "time.tick:500"]}"#)?;
    assert_eq!(wants.subscribe.len(), 2);
    Ok(())
}
