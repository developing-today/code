//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema` — `parse_wants` top-level
//! envelope, `WANTS_VERSION`, duplicate-key rejection, unknown-key tolerance, and field types):
//! - Non-object JSON roots and duplicate JSON keys are rejected
//! - `v` omitted or `v == WANTS_VERSION` (`1`) succeeds; any other `v` fails
//! - Unknown top-level keys are ignored
//! - Non-array `subscribe`/`requests` or non-string/empty `subscribe` entries fail
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{WANTS_VERSION, Wants, parse_wants};

#[test]
fn parse_wants_envelope_version_and_unknown_key_rules() {
    assert_eq!(WANTS_VERSION, 1);

    assert_eq!(parse_wants("{}").ok(), Some(Wants::default()));
    assert_eq!(parse_wants(r#"{"v":1}"#).ok(), Some(Wants::default()));
    assert_eq!(
        parse_wants(r#"{"v":1,"extra_future_field":{"a":1}}"#).ok(),
        Some(Wants::default())
    );

    for bad in [
        "",
        "null",
        "[]",
        "42",
        r#""hello""#,
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":"1"}"#,
        r#"{"v":true}"#,
        r#"{"v":null}"#,
        r#"{"v":1,"v":1}"#,
        r#"{"requests":[],"requests":[]}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected error for {bad}");
    }
}

#[test]
fn parse_wants_rejects_malformed_subscribe_and_requests_containers() {
    for bad in [
        r#"{"subscribe":"players"}"#,
        r#"{"subscribe":[123]}"#,
        r#"{"subscribe":[""]}"#,
        r#"{"requests":{}}"#,
        r#"{"requests":["not-an-object"]}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected error for {bad}");
    }
}
