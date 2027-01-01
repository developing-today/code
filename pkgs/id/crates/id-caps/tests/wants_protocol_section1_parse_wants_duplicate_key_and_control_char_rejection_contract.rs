//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`parse_wants`):
//! duplicate JSON key rejection at every nesting level, control-character asymmetry
//! between `request.id` vs `request.cap`/`subscribe`, version discipline and unknown-key
//! ignoring, strict `args` JSON-type and compact-byte limits, and leading-zero/`+`
//! subscription canonicalization prior to distinct-count limits.
//!
//! Refs #31813

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    parse_wants,
};
use serde_json::Value;

#[test]
fn parse_wants_rejects_duplicate_keys_at_top_level_request_and_nested_args() {
    let dup_cases = [
        r#"{"v":1,"v":1}"#,
        r#"{"v":2,"v":1}"#,
        r#"{"subscribe":["players"],"subscribe":["players"]}"#,
        r#"{"requests":[],"requests":[]}"#,
        r#"{"requests":[{"id":"r0","id":"r1","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","cap":"kv.get"}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":{"text":"a","text":"b"}}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":{"nested":{"k":1,"k":2}}}]}"#,
    ];

    for raw in dup_cases {
        assert!(
            parse_wants(raw).is_err(),
            "expected duplicate-key wants doc to be rejected: {raw}"
        );
    }
}

#[test]
fn parse_wants_enforces_control_char_asymmetry_between_id_vs_cap_and_subscribe()
-> Result<(), String> {
    let bad_ids = [
        r#"{"requests":[{"id":"a\u0000b","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"a\u001fb","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"a\nb","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"a\tb","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"a\u007fb","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"a\u0085b","cap":"chat.say"}]}"#,
    ];
    for raw in bad_ids {
        assert!(
            parse_wants(raw).is_err(),
            "expected control char in request.id to be rejected: {raw}"
        );
    }

    // Unlike request.id, cap and subscribe enforce byte length only at parse time.
    let cap_and_sub_ctrl =
        r#"{"subscribe":["sub\u0007x"],"requests":[{"id":"r0","cap":"cap\u0007y"}]}"#;
    let parsed = parse_wants(cap_and_sub_ctrl)
        .map_err(|err| format!("expected control char in cap/subscribe to parse: {err}"))?;
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown(String::from("sub\u{0007}x")))
    );
    assert_eq!(parsed.requests.len(), 1);
    assert_eq!(parsed.requests[0].cap, "cap\u{0007}y");
    Ok(())
}

#[test]
fn parse_wants_enforces_version_discipline_and_ignores_unknown_keys() -> Result<(), String> {
    let valid_cases = [
        r#"{}"#,
        r#"{"v":1,"extra_top":{"ignored":true},"requests":[{"id":"r0","cap":"chat.say","extra_req":42}]}"#,
    ];
    for raw in valid_cases {
        let parsed =
            parse_wants(raw).map_err(|err| format!("expected valid wants doc to parse: {err}"))?;
        if raw.contains("r0") {
            assert_eq!(parsed.requests.len(), 1);
            assert_eq!(parsed.requests[0].args, Value::Null);
        }
    }

    let invalid_versions = [
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":1.0}"#,
        r#"{"v":null}"#,
        r#"{"v":"1"}"#,
        r#"{"v":true}"#,
    ];
    for raw in invalid_versions {
        assert!(
            parse_wants(raw).is_err(),
            "expected invalid version to be rejected: {raw}"
        );
    }
    Ok(())
}

#[test]
fn parse_wants_rejects_non_object_non_null_args_and_measures_compact_args_bytes()
-> Result<(), String> {
    let invalid_args = [
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":123}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":"hello"}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":[]}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":true}]}"#,
    ];
    for raw in invalid_args {
        assert!(
            parse_wants(raw).is_err(),
            "expected non-object/non-null args to be rejected: {raw}"
        );
    }

    // Compact `{"a":""}` is 8 bytes; exact MAX_ARGS_BYTES compact object passes even with extra raw whitespace.
    let exact_val = "x".repeat(MAX_ARGS_BYTES - 8);
    let padded_exact = format!(
        "{{\"requests\":[{{\"id\":\"r0\",\"cap\":\"chat.say\",\"args\":{{   \"a\" :   \"{exact_val}\"   }}}}]}}"
    );
    assert!(parse_wants(&padded_exact).is_ok());

    let over_val = "x".repeat(MAX_ARGS_BYTES - 7);
    let compact_over = format!(
        "{{\"requests\":[{{\"id\":\"r0\",\"cap\":\"chat.say\",\"args\":{{\"a\":\"{over_val}\"}}}}]}}"
    );
    assert!(parse_wants(&compact_over).is_err());

    let explicit_null = r#"{"requests":[{"id":"r0","cap":"chat.say","args":null}]}"#;
    let parsed = parse_wants(explicit_null)
        .map_err(|err| format!("explicit null args should parse: {err}"))?;
    assert_eq!(parsed.requests[0].args, Value::Null);
    Ok(())
}

#[test]
fn parse_wants_canonicalizes_plus_and_leading_zero_subscriptions_before_distinct_limits()
-> Result<(), String> {
    let raw = r#"{
        "subscribe": [
            "time.tick:500",
            "time.tick:00500",
            "time.tick:+500",
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:05000",
            "loc.watch:+5000"
        ]
    }"#;
    let parsed = parse_wants(raw)
        .map_err(|err| format!("canonicalizable duplicate subscriptions should parse: {err}"))?;
    assert_eq!(parsed.subscribe.len(), 2);
    assert!(parsed.subscribe.contains(&Subscription::Tick(500)));
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
    );
    assert_eq!(Subscription::Tick(500).spec(), "time.tick:500");
    assert_eq!(
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS).spec(),
        "loc.watch:5000"
    );

    let mut too_many_ticks = Vec::new();
    for i in 1..=(MAX_TICK_INTERVALS + 1) {
        too_many_ticks.push(format!("\"time.tick:{}\"", i * 100));
    }
    let tick_doc = format!("{{\"subscribe\":[{}]}}", too_many_ticks.join(","));
    assert!(parse_wants(&tick_doc).is_err());

    let mut too_many_locs = Vec::new();
    for i in 0..=MAX_LOC_WATCHES {
        too_many_locs.push(format!(
            "\"loc.watch:{}\"",
            MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1_000
        ));
    }
    let loc_doc = format!("{{\"subscribe\":[{}]}}", too_many_locs.join(","));
    assert!(parse_wants(&loc_doc).is_err());
    Ok(())
}
