//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — duplicate JSON
//! keys, container types, and control-character asymmetry):
//! - Duplicate JSON keys anywhere in the document (top-level, per-request, or nested `args`) are
//!   rejected at parse time
//! - Non-object top-level values and non-array `subscribe`/`requests` values (including `null`)
//!   are rejected
//! - `request.id` rejects control characters (`\u0000`, `\n`, `\t`, `\u001f`, `\u007f`) and
//!   duplicates within `requests`, whereas `request.cap` and `subscribe` specs enforce byte length
//!   only at parse time
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{Subscription, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn duplicate_json_keys_are_rejected_at_top_level_request_and_nested_args() {
    for dup in [
        r#"{"v": 1, "v": 1}"#,
        r#"{"subscribe": [], "subscribe": []}"#,
        r#"{"requests": [{"id": "r0", "id": "r1", "cap": "time.now"}]}"#,
        r#"{"requests": [{"id": "r0", "cap": "chat.say", "args": {"text": "a", "text": "b"}}]}"#,
    ] {
        assert!(
            parse_wants(dup).is_err(),
            "expected duplicate-key error for {dup}"
        );
    }
}

#[test]
fn non_object_top_level_and_non_array_subscribe_or_requests_are_rejected() {
    for bad in [
        "[]",
        "null",
        "42",
        "\"wants\"",
        "true",
        r#"{"subscribe": null}"#,
        r#"{"subscribe": {}}"#,
        r#"{"subscribe": "players"}"#,
        r#"{"requests": null}"#,
        r#"{"requests": {}}"#,
        r#"{"requests": "r0"}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected type error for {bad}");
    }
}

#[test]
fn request_id_rejects_control_chars_and_duplicates_while_cap_and_subscribe_allow_control_chars()
-> TestResult {
    for bad_id in [
        r#"{"requests":[{"id":"","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"a\nb","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"a\tb","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"a\u0000b","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"a\u001fb","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"a\u007fb","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"random.u64"}]}"#,
    ] {
        assert!(parse_wants(bad_id).is_err(), "expected error for {bad_id}");
    }

    // By spec §1, `subscribe` specs and `request.cap` check byte length only at parse time.
    let doc = r#"{"subscribe":["sub\tctrl"],"requests":[{"id":"ok-1","cap":"cap\nctrl"}]}"#;
    let wants = parse_wants(doc)?;
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown("sub\tctrl".to_owned()))
    );
    assert_eq!(wants.requests.len(), 1);
    assert_eq!(wants.requests[0].cap, "cap\nctrl");
    Ok(())
}
