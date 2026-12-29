//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`## 1. Document Schema (parse_wants)`):
//! envelope size/type/version checks, duplicate-key rejection, unknown-key tolerance,
//! subscription deduplication & canonicalization, and request `id`/`cap`/`args` validation.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, WANTS_VERSION, parse_wants,
};

#[test]
fn parse_wants_envelope_size_type_version_and_duplicate_key_rules() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 65_536);

    assert!(parse_wants("{}").is_ok());
    assert!(parse_wants(r#"{"v":1,"extra_top_key":{"ignored":true}}"#).is_ok());

    for invalid_doc in [
        "[]",
        "null",
        "42",
        r#"{"v":2}"#,
        r#"{"v":0}"#,
        r#"{"v":null}"#,
        r#"{"v":1.0}"#,
        r#"{"v":1,"v":1}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":{"a":1,"a":2}}]}"#,
        r#"{"subscribe":null}"#,
        r#"{"requests":null}"#,
    ] {
        assert!(
            parse_wants(invalid_doc).is_err(),
            "expected invalid wants envelope to fail: {invalid_doc}"
        );
    }

    let padding = " ".repeat(MAX_WANTS_BYTES - 2);
    let exact_doc = format!("{{{padding}}}");
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact_doc).is_ok());

    let over_doc = format!("{{{padding} }}");
    assert_eq!(over_doc.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over_doc).is_err());
}

#[test]
fn parse_wants_subscribe_deduplication_canonicalization_and_bounds() {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let doc = r#"{
        "v": 1,
        "subscribe": [
            "players",
            "players",
            "time.tick:00500",
            "time.tick:+500",
            "time.tick:500",
            "loc.watch",
            "loc.watch:05000",
            "loc.watch:+5000",
            "loc.watch:4999",
            "time.tick:0",
            "custom.unknown"
        ]
    }"#;
    let parsed = parse_wants(doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert!(wants.subscribe.contains(&Subscription::Players));
        assert!(wants.subscribe.contains(&Subscription::Tick(500)));
        assert!(wants.subscribe.contains(&Subscription::LocWatch(5_000)));
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("time.tick:0".to_owned()))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("custom.unknown".to_owned()))
        );
        assert_eq!(wants.subscribe.len(), 6);
    }

    let five_ticks =
        r#"{"subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"]}"#;
    assert!(parse_wants(five_ticks).is_err());

    let five_watches = r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    assert!(parse_wants(five_watches).is_err());

    assert!(parse_wants(r#"{"subscribe":[""]}"#).is_err());
    let long_spec = "a".repeat(MAX_NAME_BYTES + 1);
    let long_spec_doc = format!(r#"{{"subscribe":["{long_spec}"]}}"#);
    assert!(parse_wants(&long_spec_doc).is_err());

    let too_many_subs: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!(r#""sub_{i}""#))
        .collect();
    let too_many_subs_doc = format!(r#"{{"subscribe":[{}]}}"#, too_many_subs.join(","));
    assert!(parse_wants(&too_many_subs_doc).is_err());
}

#[test]
fn parse_wants_requests_order_id_cap_and_args_rules() {
    assert_eq!(MAX_ARGS_BYTES, 8_192);

    let doc = r#"{
        "requests": [
            {"id": "first", "cap": "chat.say", "extra_req_key": 123},
            {"id": "second", "cap": "kv.get", "args": null},
            {"id": "third", "cap": "kv.set", "args": {"key": "k", "value": 1}}
        ]
    }"#;
    let parsed = parse_wants(doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.requests.len(), 3);
        assert_eq!(wants.requests[0].id, "first");
        assert!(wants.requests[0].args.is_null());
        assert_eq!(wants.requests[1].id, "second");
        assert!(wants.requests[1].args.is_null());
        assert_eq!(wants.requests[2].id, "third");
        assert!(wants.requests[2].args.is_object());
    }

    for invalid_req in [
        r#"{"requests":[{"id":"","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"bad\nid","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"dup","cap":"chat.say"},{"id":"dup","cap":"kv.get"}]}"#,
        r#"{"requests":[{"id":"r1","cap":""}]}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":42}]}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":"str"}]}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":[1,2]}]}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":true}]}"#,
    ] {
        assert!(
            parse_wants(invalid_req).is_err(),
            "expected invalid request entry to fail: {invalid_req}"
        );
    }

    let big_val = "x".repeat(MAX_ARGS_BYTES);
    let over_args_doc =
        format!(r#"{{"requests":[{{"id":"big","cap":"kv.set","args":{{"v":"{big_val}"}}}}]}}"#);
    assert!(parse_wants(&over_args_doc).is_err());
}
