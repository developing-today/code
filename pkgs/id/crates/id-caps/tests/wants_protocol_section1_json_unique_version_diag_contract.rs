//! Contract tests pinning `WANTS_PROTOCOL.md` §1 (`parse_wants` Unicode-escaped
//! duplicate-key rejection across nesting depths, strict `v` version checking,
//! request `args` type-mismatch diagnostics, top-level framing rejections, and
//! `Subscription::spec()` round-trip idempotence) against `id_caps::world_caps`.

use std::error::Error;

use id_caps::world_caps::{MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants};

#[test]
fn unicode_escaped_duplicate_keys_are_rejected_at_every_depth() -> Result<(), Box<dyn Error>> {
    let cases = [
        (r#"{"v":1,"\u0076":1}"#, "v"),
        (
            r#"{"v":1,"subscribe":["players"],"\u0073ubscribe":["players"]}"#,
            "subscribe",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","\u0069d":"r1"}]}"#,
            "id",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":{"k":1,"\u006b":2}}]}"#,
            "k",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":{"items":[{"x":1,"\u0078":2}]}}]}"#,
            "x",
        ),
        (
            r#"{"v":1,"ignored":{"nested":{"a":1,"\u0061":2}}}"#,
            "a",
        ),
    ];

    for (doc, repeated_key) in cases {
        let err = match parse_wants(doc) {
            Ok(_) => {
                return Err(format!(
                    "expected Unicode-escaped duplicate key {repeated_key:?} to fail"
                )
                .into());
            }
            Err(err) => err,
        };
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("duplicate JSON object key")
                && rendered.contains(&format!("{repeated_key:?}")),
            "expected error naming duplicate key {repeated_key:?}, got: {rendered}"
        );
    }
    Ok(())
}

#[test]
fn version_field_rejects_all_non_u64_one_representations() -> Result<(), Box<dyn Error>> {
    let invalid_versions = [
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":-1}"#,
        r#"{"v":1.0}"#,
        r#"{"v":1e0}"#,
        r#"{"v":"1"}"#,
        r#"{"v":true}"#,
        r#"{"v":false}"#,
        r#"{"v":null}"#,
        r#"{"v":[]}"#,
        r#"{"v":{}}"#,
    ];

    for doc in invalid_versions {
        let err = match parse_wants(doc) {
            Ok(_) => return Err(format!("expected invalid version doc {doc} to fail").into()),
            Err(err) => err,
        };
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("unsupported wants version"),
            "expected unsupported wants version for {doc}, got: {rendered}"
        );
    }

    // Absent "v" and integer 1 are accepted.
    assert!(parse_wants("{}").is_ok());
    assert!(parse_wants(r#"{"v":1}"#).is_ok());
    Ok(())
}

#[test]
fn request_args_type_mismatch_reports_exact_rejected_kind() -> Result<(), Box<dyn Error>> {
    let cases = [
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":42}]}"#,
            "not a number",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":"hello"}]}"#,
            "not a string",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":[1,2]}]}"#,
            "not an array",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":true}]}"#,
            "not a boolean",
        ),
    ];

    for (doc, expected_fragment) in cases {
        let err = match parse_wants(doc) {
            Ok(_) => {
                return Err(format!(
                    "expected non-object args ({expected_fragment}) to fail"
                )
                .into());
            }
            Err(err) => err,
        };
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("request args must be a JSON object or null")
                && rendered.contains(expected_fragment),
            "expected diagnostic containing {expected_fragment:?}, got: {rendered}"
        );
    }
    Ok(())
}

#[test]
fn top_level_non_object_empty_and_trailing_tokens_are_rejected() -> Result<(), Box<dyn Error>> {
    let non_json_or_trailing = ["", "   ", "{} {}", "{} 1"];
    for doc in non_json_or_trailing {
        let err = match parse_wants(doc) {
            Ok(_) => return Err(format!("expected malformed doc {doc:?} to fail").into()),
            Err(err) => err,
        };
        assert!(
            format!("{err:#}").contains("wants is not JSON"),
            "expected JSON parse error for {doc:?}, got: {err:#}"
        );
    }

    let non_objects = ["null", "true", "123", "\"hello\"", "[]"];
    for doc in non_objects {
        let err = match parse_wants(doc) {
            Ok(_) => return Err(format!("expected non-object doc {doc:?} to fail").into()),
            Err(err) => err,
        };
        assert!(
            format!("{err:#}").contains("wants must be a JSON object"),
            "expected top-level object error for {doc:?}, got: {err:#}"
        );
    }
    Ok(())
}

#[test]
fn subscription_spec_canonicalization_is_parse_idempotent() {
    let cases = [
        ("players", Subscription::Players, "players", "players"),
        (
            "time.tick:00500",
            Subscription::Tick(500),
            "time.tick",
            "time.tick:500",
        ),
        (
            "time.tick:+250",
            Subscription::Tick(250),
            "time.tick",
            "time.tick:250",
        ),
        (
            "loc.watch",
            Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS),
            "loc.watch",
            "loc.watch:5000",
        ),
        (
            "loc.watch:+05000",
            Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS),
            "loc.watch",
            "loc.watch:5000",
        ),
        (
            "loc.watch:4999",
            Subscription::Unknown("loc.watch:4999".to_owned()),
            "loc.watch:4999",
            "loc.watch:4999",
        ),
        (
            "custom.event",
            Subscription::Unknown("custom.event".to_owned()),
            "custom.event",
            "custom.event",
        ),
    ];

    for (raw, expected_sub, expected_cap, expected_spec) in cases {
        let parsed = Subscription::parse(raw);
        assert_eq!(parsed, expected_sub, "raw={raw:?}");
        assert_eq!(parsed.cap(), expected_cap, "raw={raw:?}");
        let canonical = parsed.spec();
        assert_eq!(canonical, expected_spec, "raw={raw:?}");
        assert_eq!(
            Subscription::parse(&canonical),
            parsed,
            "canonical spec {canonical:?} must round-trip idempotently"
        );
    }
}
