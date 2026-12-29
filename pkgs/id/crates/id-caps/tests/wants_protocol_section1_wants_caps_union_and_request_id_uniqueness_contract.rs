//! Contract tests for `WANTS_PROTOCOL.md` Section 1 ("Document Schema (`parse_wants`)")
//! covering `Wants::caps()` union across subscriptions and requests, `Subscription::cap()`
//! and `Subscription::spec()` canonicalization, `request.id` uniqueness and control-char
//! rejection vs `request.cap` byte-length-only parsing, and omitted/null `args` defaults.

use std::collections::BTreeSet;

use anyhow::Result;
use id_caps::world_caps::{
    MAX_NAME_BYTES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, WANTS_VERSION, parse_wants,
};

#[test]
fn wants_caps_unions_known_and_unknown_subscriptions_with_requests() -> Result<()> {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let doc = r#"{
        "v": 1,
        "subscribe": ["players", "time.tick:+00500", "loc.watch", "custom.feed"],
        "requests": [
            { "id": "r0", "cap": "chat.say", "args": { "text": "hi" } },
            { "id": "r1", "cap": "chat.say" }
        ]
    }"#;

    let wants = parse_wants(doc)?;

    let expected_caps: BTreeSet<String> = [
        "players",
        "time.tick",
        "loc.watch",
        "custom.feed",
        "chat.say",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(wants.caps(), expected_caps);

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
            .contains(&Subscription::Unknown(String::from("custom.feed")))
    );

    assert_eq!(Subscription::Players.cap(), "players");
    assert_eq!(Subscription::Players.spec(), "players");
    assert_eq!(Subscription::Tick(500).cap(), "time.tick");
    assert_eq!(Subscription::Tick(500).spec(), "time.tick:500");
    assert_eq!(Subscription::LocWatch(5_000).cap(), "loc.watch");
    assert_eq!(Subscription::LocWatch(5_000).spec(), "loc.watch:5000");
    assert_eq!(
        Subscription::Unknown(String::from("custom.feed")).cap(),
        "custom.feed"
    );
    assert_eq!(
        Subscription::Unknown(String::from("custom.feed")).spec(),
        "custom.feed"
    );
    Ok(())
}

#[test]
fn request_id_enforces_uniqueness_and_no_control_chars_while_cap_allows_control_bytes() -> Result<()> {
    let dup_ids = r#"{
        "requests": [
            { "id": "dup", "cap": "chat.say" },
            { "id": "dup", "cap": "kv.get" }
        ]
    }"#;
    assert!(parse_wants(dup_ids).is_err());

    let ctrl_id = r#"{ "requests": [{ "id": "bad\nid", "cap": "chat.say" }] }"#;
    assert!(parse_wants(ctrl_id).is_err());

    let ctrl_cap = r#"{ "requests": [{ "id": "ok-id", "cap": "cap\twith\tctrl" }] }"#;
    let wants = parse_wants(ctrl_cap)?;
    assert_eq!(wants.requests.len(), 1);
    assert_eq!(wants.requests[0].cap, "cap\twith\tctrl");
    assert_eq!(wants.requests[0].args, serde_json::Value::Null);
    Ok(())
}

#[test]
fn request_args_default_to_null_and_reject_non_object_non_null_values() -> Result<()> {
    let omitted_and_null = r#"{
        "requests": [
            { "id": "r0", "cap": "time.now" },
            { "id": "r1", "cap": "time.now", "args": null },
            { "id": "r2", "cap": "chat.say", "args": { "text": "ok" } }
        ]
    }"#;
    let wants = parse_wants(omitted_and_null)?;
    assert_eq!(wants.requests.len(), 3);
    assert_eq!(wants.requests[0].id, "r0");
    assert_eq!(wants.requests[0].args, serde_json::Value::Null);
    assert_eq!(wants.requests[1].id, "r1");
    assert_eq!(wants.requests[1].args, serde_json::Value::Null);
    assert!(wants.requests[2].args.is_object());

    for bad_args in [
        r#"{ "requests": [{ "id": "r0", "cap": "a", "args": 42 }] }"#,
        r#"{ "requests": [{ "id": "r0", "cap": "a", "args": "str" }] }"#,
        r#"{ "requests": [{ "id": "r0", "cap": "a", "args": [1, 2] }] }"#,
        r#"{ "requests": [{ "id": "r0", "cap": "a", "args": true }] }"#,
    ] {
        assert!(
            parse_wants(bad_args).is_err(),
            "expected non-object/non-null args to be rejected: {bad_args}"
        );
    }
    Ok(())
}

#[test]
fn name_byte_bounds_apply_to_subscribe_request_id_and_request_cap() {
    let max_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);

    let ok_doc = format!(
        r#"{{"subscribe":["{max_name}"],"requests":[{{"id":"{max_name}","cap":"{max_name}"}}]}}"#
    );
    assert!(parse_wants(&ok_doc).is_ok());

    let over_sub = format!(r#"{{"subscribe":["{over_name}"]}}"#);
    let over_id = format!(r#"{{"requests":[{{"id":"{over_name}","cap":"ok"}}]}}"#);
    let over_cap = format!(r#"{{"requests":[{{"id":"ok","cap":"{over_name}"}}]}}"#);
    assert!(parse_wants(&over_sub).is_err());
    assert!(parse_wants(&over_id).is_err());
    assert!(parse_wants(&over_cap).is_err());
}
