//! Contract tests pinning `WANTS_PROTOCOL.md` Section 1 (`parse_wants` version,
//! defaults, unknown-key ignoring, duplicate-key rejection, request id/cap/args
//! validation, and `Subscription::parse` / `spec()` / `cap()` rules).
//!
//! Refs #31813

use anyhow::Result;
use id_caps::world_caps::{
    MAX_NAME_BYTES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, WANTS_VERSION, parse_wants,
};

#[test]
fn parse_wants_version_defaults_unknown_keys_and_duplicate_key_rejection() -> Result<()> {
    assert_eq!(WANTS_VERSION, 1);

    // Omitted `v`, `subscribe`, and `requests` default to empty collections.
    let empty = parse_wants("{}")?;
    assert!(empty.subscribe.is_empty());
    assert!(empty.requests.is_empty());

    // Unknown top-level and per-request keys are silently ignored.
    let with_extras = parse_wants(
        r#"{
            "v": 1,
            "extra_top": [1, 2, 3],
            "requests": [{"id": "r0", "cap": "time.now", "extra_req": true}]
        }"#,
    )?;
    assert_eq!(with_extras.requests.len(), 1);
    assert_eq!(with_extras.requests[0].id, "r0");
    assert_eq!(with_extras.requests[0].cap, "time.now");
    assert!(with_extras.requests[0].args.is_null());

    // Invalid versions (`v != 1`, float `1.0`, null, string) are rejected.
    for bad_v in [
        r#"{"v": 0}"#,
        r#"{"v": 2}"#,
        r#"{"v": 1.0}"#,
        r#"{"v": null}"#,
        r#"{"v": "1"}"#,
    ] {
        assert!(parse_wants(bad_v).is_err());
    }

    // Duplicate keys anywhere in the JSON document are rejected.
    assert!(parse_wants(r#"{"v": 1, "v": 1}"#).is_err());
    assert!(
        parse_wants(
            r#"{"requests": [{"id": "r0", "cap": "chat.say", "args": {"text": "a", "text": "b"}}]}"#
        )
        .is_err()
    );

    // Non-object roots and null `subscribe` / `requests` are rejected.
    for bad_shape in [
        "[]",
        "null",
        "42",
        r#""wants""#,
        r#"{"subscribe": null}"#,
        r#"{"requests": null}"#,
    ] {
        assert!(parse_wants(bad_shape).is_err());
    }

    Ok(())
}

#[test]
fn parse_wants_request_id_cap_order_and_args_type_rules() -> Result<()> {
    // Request order is preserved, and omitted or explicit `null` args both become Null.
    let ordered = parse_wants(
        r#"{
            "requests": [
                {"id": "r1", "cap": "time.now"},
                {"id": "r0", "cap": "chat.say", "args": {"text": "hi"}},
                {"id": "r2", "cap": "world.info", "args": null}
            ]
        }"#,
    )?;
    let ids: Vec<&str> = ordered.requests.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["r1", "r0", "r2"]);
    assert!(ordered.requests[0].args.is_null());
    assert!(ordered.requests[1].args.is_object());
    assert!(ordered.requests[2].args.is_null());

    // Non-object / non-null `args` are rejected.
    for bad_args in [
        r#"{"requests": [{"id": "r0", "cap": "records.read", "args": 123}]}"#,
        r#"{"requests": [{"id": "r0", "cap": "records.read", "args": "str"}]}"#,
        r#"{"requests": [{"id": "r0", "cap": "records.read", "args": []}]}"#,
        r#"{"requests": [{"id": "r0", "cap": "records.read", "args": true}]}"#,
    ] {
        assert!(parse_wants(bad_args).is_err());
    }

    // `request.id` rejects empty, >MAX_NAME_BYTES, duplicates, and control chars.
    let long_name = "x".repeat(MAX_NAME_BYTES + 1);
    let too_long_id = format!(r#"{{"requests": [{{"id": "{long_name}", "cap": "time.now"}}]}}"#);
    assert!(parse_wants(&too_long_id).is_err());
    assert!(parse_wants(r#"{"requests": [{"id": "", "cap": "time.now"}]}"#).is_err());
    assert!(
        parse_wants(r#"{"requests": [{"id": "dup", "cap": "time.now"}, {"id": "dup", "cap": "world.info"}]}"#)
            .is_err()
    );
    assert!(parse_wants(r#"{"requests": [{"id": "bad\nid", "cap": "time.now"}]}"#).is_err());

    // `request.cap` enforces byte length only (control chars are not rejected at parse time).
    let too_long_cap = format!(r#"{{"requests": [{{"id": "r0", "cap": "{long_name}"}}]}}"#);
    assert!(parse_wants(&too_long_cap).is_err());
    assert!(parse_wants(r#"{"requests": [{"id": "r0", "cap": ""}]}"#).is_err());
    let ctrl_cap = parse_wants(r#"{"requests": [{"id": "r0", "cap": "custom\ncap"}]}"#)?;
    assert_eq!(ctrl_cap.requests[0].cap, "custom\ncap");

    Ok(())
}

#[test]
fn parse_wants_subscription_canonicalization_dedup_and_unknown_fallback() -> Result<()> {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5000);

    let wants = parse_wants(
        r#"{
            "subscribe": [
                "players",
                "time.tick:00500",
                "time.tick:+500",
                "time.tick:500",
                "time.tick:0",
                "time.tick:abc",
                "loc.watch",
                "loc.watch:05000",
                "loc.watch:+5000",
                "loc.watch:4999",
                "loc.watch:bad",
                "custom.event"
            ]
        }"#,
    )?;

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
            .contains(&Subscription::Unknown(String::from("time.tick:0")))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown(String::from("time.tick:abc")))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown(String::from("loc.watch:4999")))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown(String::from("loc.watch:bad")))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown(String::from("custom.event")))
    );
    // 12 raw entries deduplicate into 8 distinct Subscription values.
    assert_eq!(wants.subscribe.len(), 8);

    assert_eq!(Subscription::Players.spec(), "players");
    assert_eq!(Subscription::Tick(500).spec(), "time.tick:500");
    assert_eq!(
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS).spec(),
        "loc.watch:5000"
    );
    let unknown = Subscription::parse("custom.event");
    assert_eq!(unknown.cap(), "custom.event");

    Ok(())
}
