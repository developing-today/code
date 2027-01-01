//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — duplicate JSON
//! key rejection, root object shape, forward-compatible unknown keys, and entry uniqueness):
//! - Duplicate JSON keys at root or inside request objects fail (#7621 / #6520)
//! - Non-object roots (`[]`, `"s"`, `42`, `true`, `null`) fail
//! - Unknown top-level keys are ignored for forward compatibility
//! - Duplicate `subscribe` specs deduplicate; duplicate `requests[].id` values fail
//! - Empty string `subscribe`, `id`, or `cap` values fail
//!
//! Refs #2341, #31813.

use id_caps::world_caps::parse_wants;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn parse_wants_rejects_duplicate_json_keys_and_non_object_roots() {
    for bad in [
        r#"{"v": 1, "v": 1}"#,
        r#"{"requests": [{"id": "r1", "id": "r2", "cap": "time.now"}]}"#,
        "[]",
        r#""hello""#,
        "42",
        "true",
        "null",
    ] {
        assert!(parse_wants(bad).is_err(), "expected parse error for {bad}");
    }
}

#[test]
fn parse_wants_ignores_unknown_top_level_keys_and_deduplicates_subscribe() -> TestResult {
    let doc = r#"{
        "v": 1,
        "future_field": {"nested": [1, 2, 3]},
        "subscribe": ["chat.message", "chat.message"],
        "requests": [{"id": "r1", "cap": "time.now"}]
    }"#;
    let parsed = parse_wants(doc)?;
    assert_eq!(parsed.subscribe.len(), 1);
    assert_eq!(parsed.requests.len(), 1);
    Ok(())
}

#[test]
fn parse_wants_rejects_duplicate_request_ids_and_empty_identifiers() {
    for bad in [
        r#"{"requests": [{"id": "dup", "cap": "time.now"}, {"id": "dup", "cap": "time.now"}]}"#,
        r#"{"subscribe": [""]}"#,
        r#"{"requests": [{"id": "", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "r1", "cap": ""}]}"#,
        r#"{"subscribe": "chat.message"}"#,
        r#"{"requests": {}}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected schema error for {bad}");
    }
}
