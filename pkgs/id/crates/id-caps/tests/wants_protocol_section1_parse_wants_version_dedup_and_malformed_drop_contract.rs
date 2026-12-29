//! Contract tests for `WANTS_PROTOCOL.md` Section 1
//! (`## 1. Document Schema (\`parse_wants\`)`).
//!
//! Pins `parse_wants` version validation (`v` omitted or `1`, rejecting floats/
//! strings/null), duplicate-key rejection (top-level and nested in `args`),
//! unknown-key tolerance, pre-dedup `MAX_WANTS_ENTRIES` enforcement,
//! `time.tick` / `loc.watch` leading-zero and `+` canonicalization and
//! distinct-interval caps, `request.id` control-char vs `cap`/`subscribe`
//! asymmetry, and `args` object-or-null + compact-byte-bound enforcement.

use anyhow::Result;
use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants,
};

#[test]
fn parse_wants_enforces_version_and_rejects_duplicate_json_keys() -> Result<()> {
    assert!(parse_wants("{}").is_ok());
    assert!(parse_wants(r#"{"v":1}"#).is_ok());
    assert!(parse_wants(r#"{"v":1,"extra_top":true}"#).is_ok());

    for bad in [
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":1.0}"#,
        r#"{"v":"1"}"#,
        r#"{"v":null}"#,
        r#"{"v":-1}"#,
        r#"{"v":1,"v":1}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":{"a":1,"a":2}}]}"#,
        r#"{"subscribe":null}"#,
        r#"{"requests":null}"#,
        "[]",
    ] {
        assert!(parse_wants(bad).is_err(), "expected error for input: {bad}");
    }

    Ok(())
}

#[test]
fn parse_wants_deduplicates_canonical_tick_and_loc_watch_and_caps_distinct_intervals() -> Result<()>
{
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "players",
            "time.tick:500",
            "time.tick:00500",
            "time.tick:+500",
            "time.tick:0",
            "time.tick:abc",
            "loc.watch",
            "loc.watch:05000",
            "loc.watch:+5000",
            "loc.watch:4999"
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert!(wants.subscribe.contains(&Subscription::Players));
    assert!(wants.subscribe.contains(&Subscription::Tick(500)));
    assert!(
        wants
            .subscribe
            .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown("time.tick:0".to_owned()))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown("time.tick:abc".to_owned()))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
    );
    assert_eq!(Subscription::Tick(500).spec(), "time.tick:500");
    assert_eq!(
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS).spec(),
        "loc.watch:5000"
    );
    assert_eq!(wants.subscribe.len(), 6);

    // 5 distinct time.tick intervals exceed MAX_TICK_INTERVALS (4)
    let five_ticks = r#"{"subscribe":["time.tick:100","time.tick:200","time.tick:300","time.tick:400","time.tick:500"]}"#;
    assert!(parse_wants(five_ticks).is_err());

    // 5 distinct loc.watch intervals exceed MAX_LOC_WATCHES (4)
    let five_loc = r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    assert!(parse_wants(five_loc).is_err());

    // Raw subscribe array length > MAX_WANTS_ENTRIES rejected even if all entries are duplicates
    let dup_specs: Vec<&str> = vec!["\"players\""; MAX_WANTS_ENTRIES + 1];
    let over_raw = format!(r#"{{"subscribe":[{}]}}"#, dup_specs.join(","));
    assert!(parse_wants(&over_raw).is_err());

    Ok(())
}

#[test]
fn parse_wants_enforces_request_id_control_chars_args_types_and_compact_size() -> Result<()> {
    // Unknown per-request keys ignored; omitted args defaults to null; order preserved.
    let doc = r#"{
        "requests": [
            {"id": "first", "cap": "world.info", "unknown_field": 42},
            {"id": "second", "cap": "chat.say", "args": null}
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert_eq!(wants.requests.len(), 2);
    assert_eq!(wants.requests[0].id, "first");
    assert_eq!(wants.requests[0].args, serde_json::Value::Null);
    assert_eq!(wants.requests[1].id, "second");
    assert_eq!(wants.requests[1].args, serde_json::Value::Null);

    // Duplicate request.id rejected; control chars in request.id rejected.
    assert!(
        parse_wants(r#"{"requests":[{"id":"dup","cap":"a"},{"id":"dup","cap":"b"}]}"#).is_err()
    );
    assert!(parse_wants(r#"{"requests":[{"id":"bad\nid","cap":"world.info"}]}"#).is_err());

    // Control chars in subscribe spec and request.cap are not rejected at parse_wants time.
    assert!(parse_wants(r#"{"subscribe":["sub\tname"]}"#).is_ok());
    assert!(parse_wants(r#"{"requests":[{"id":"ok1","cap":"cap\tname"}]}"#).is_ok());

    // Non-object / non-null args rejected.
    for bad_args in ["123", "\"str\"", "[1,2]", "true"] {
        let input = format!(r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{bad_args}}}]}}"#);
        assert!(
            parse_wants(&input).is_err(),
            "expected args error for {bad_args}"
        );
    }

    // Raw whitespace inside args does not count against MAX_ARGS_BYTES.
    let padding = " ".repeat(MAX_ARGS_BYTES + 64);
    let spaced_args = format!(
        r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{{padding}"text":"hi"}}}}]}}"#
    );
    let parsed = parse_wants(&spaced_args)?;
    assert_eq!(parsed.requests[0].args, serde_json::json!({"text": "hi"}));

    // Compact args exceeding MAX_ARGS_BYTES is rejected.
    let huge_val = "a".repeat(MAX_ARGS_BYTES);
    let over_compact =
        format!(r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{"t":"{huge_val}"}}}}]}}"#);
    assert!(parse_wants(&over_compact).is_err());

    Ok(())
}
