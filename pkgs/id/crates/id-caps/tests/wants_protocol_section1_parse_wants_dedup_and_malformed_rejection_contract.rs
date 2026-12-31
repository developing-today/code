//! Contract tests pinning `WANTS_PROTOCOL.md` Section 1 (lines 14-85):
//! `parse_wants` duplicate-key rejection, `v` strict integer validation,
//! silent ignoring of unknown keys, subscription canonicalization and
//! deduplication ordering against `MAX_WANTS_ENTRIES` / `MAX_TICK_INTERVALS` /
//! `MAX_LOC_WATCHES`, malformed interval fallback to `Subscription::Unknown`,
//! request `id`/`args` validation, and `Wants::caps()` aggregation.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS,
    Subscription, parse_wants,
};

#[test]
fn rejects_duplicate_json_keys_at_top_level_and_nested_args() {
    let dup_version = r#"{"v":1,"v":1}"#;
    assert!(parse_wants(dup_version).is_err());

    let dup_subscribe = r#"{"subscribe":["players"],"subscribe":[]}"#;
    assert!(parse_wants(dup_subscribe).is_err());

    let dup_requests = r#"{"requests":[],"requests":[]}"#;
    assert!(parse_wants(dup_requests).is_err());

    let dup_nested_args =
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":{"text":"a","text":"b"}}]}"#;
    assert!(parse_wants(dup_nested_args).is_err());
}

#[test]
fn enforces_version_type_and_ignores_unknown_keys() {
    assert!(parse_wants(r#"{}"#).is_ok());
    assert!(parse_wants(r#"{"v":1,"extra_top":123}"#).is_ok());

    for bad_top in [r#"[]"#, r#"null"#, r#""hello""#, r#"42"#, r#"true"#] {
        assert!(parse_wants(bad_top).is_err());
    }

    for bad_v in [
        r#"{"v":null}"#,
        r#"{"v":1.0}"#,
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":"1"}"#,
        r#"{"v":true}"#,
    ] {
        assert!(parse_wants(bad_v).is_err());
    }

    // subscribe and requests must be JSON arrays when present, never null.
    assert!(parse_wants(r#"{"subscribe":null}"#).is_err());
    assert!(parse_wants(r#"{"requests":null}"#).is_err());

    // Unknown per-request keys are silently ignored.
    let parsed = parse_wants(
        r#"{"v":1,"requests":[{"id":"r0","cap":"time.now","extra_field":"ignored"}]}"#,
    );
    let Ok(wants) = parsed else {
        assert!(parsed.is_ok());
        return;
    };
    assert_eq!(wants.requests.len(), 1);
    assert_eq!(wants.requests[0].id, "r0");
    assert_eq!(wants.requests[0].cap, "time.now");
    assert_eq!(wants.requests[0].args, serde_json::Value::Null);
}

#[test]
fn subscription_dedup_canonicalization_and_bound_ordering() {
    // Leading zeros and '+' canonicalize and deduplicate BEFORE interval-count caps are checked.
    let doc = r#"{
        "subscribe": [
            "time.tick:500",
            "time.tick:00500",
            "time.tick:+500",
            "time.tick:1000",
            "time.tick:2000",
            "time.tick:3000",
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:05000",
            "loc.watch:+5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000"
        ]
    }"#;
    let parsed = parse_wants(doc);
    let Ok(wants) = parsed else {
        assert!(parsed.is_ok());
        return;
    };

    let tick_count = wants
        .subscribe
        .iter()
        .filter(|s| matches!(s, Subscription::Tick(_)))
        .count();
    let loc_count = wants
        .subscribe
        .iter()
        .filter(|s| matches!(s, Subscription::LocWatch(_)))
        .count();
    assert_eq!(tick_count, MAX_TICK_INTERVALS);
    assert_eq!(loc_count, MAX_LOC_WATCHES);
    assert_eq!(Subscription::Tick(500).spec(), "time.tick:500");
    assert_eq!(
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS).spec(),
        "loc.watch:5000"
    );

    // 5 distinct tick intervals or 5 distinct loc.watch intervals fail parse_wants.
    let too_many_ticks = r#"{"subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"]}"#;
    assert!(parse_wants(too_many_ticks).is_err());

    let too_many_loc = r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    assert!(parse_wants(too_many_loc).is_err());

    // Raw subscribe array length > MAX_WANTS_ENTRIES is rejected BEFORE deduplication.
    let repeated: Vec<&str> = vec!["\"players\""; MAX_WANTS_ENTRIES + 1];
    let over_raw_limit = format!(r#"{{"subscribe":[{}]}}"#, repeated.join(","));
    assert!(parse_wants(&over_raw_limit).is_err());
}

#[test]
fn malformed_tick_and_loc_watch_specs_fall_back_to_unknown() {
    let specs = [
        "time.tick:0",
        "time.tick:abc",
        "time.tick:-100",
        "loc.watch:4999",
        "loc.watch:abc",
        "loc.watch:5000ms",
    ];
    let json_items: Vec<String> = specs.iter().map(|s| format!(r#""{s}""#)).collect();
    let doc = format!(r#"{{"subscribe":[{}]}}"#, json_items.join(","));

    let parsed = parse_wants(&doc);
    let Ok(wants) = parsed else {
        assert!(parsed.is_ok());
        return;
    };

    for spec in specs {
        let sub = Subscription::parse(spec);
        assert_eq!(sub, Subscription::Unknown(spec.to_owned()));
        assert_eq!(sub.cap(), spec);
        assert_eq!(sub.spec(), spec);
        assert!(wants.subscribe.contains(&sub));
    }
}

#[test]
fn request_id_args_validation_order_and_caps_aggregation() {
    // Duplicate request ids rejected.
    assert!(
        parse_wants(r#"{"requests":[{"id":"r0","cap":"time.now"},{"id":"r0","cap":"time.now"}]}"#)
            .is_err()
    );

    // Control characters rejected in request.id.
    assert!(parse_wants(r#"{"requests":[{"id":"r0\n","cap":"time.now"}]}"#).is_err());

    // Non-object / non-null request.args rejected (number, string, array, boolean).
    for bad_args in ["123", r#""text""#, "[]", "true"] {
        let doc = format!(r#"{{"requests":[{{"id":"r0","cap":"time.now","args":{bad_args}}}]}}"#);
        assert!(parse_wants(&doc).is_err());
    }

    // Valid requests preserve input order and Wants::caps() aggregates subscriptions + requests.
    let doc = r#"{
        "v": 1,
        "subscribe": ["players", "time.tick:1000", "loc.watch"],
        "requests": [
            {"id": "b", "cap": "chat.say", "args": {"text": "hi"}},
            {"id": "a", "cap": "time.now", "args": null}
        ]
    }"#;
    let parsed = parse_wants(doc);
    let Ok(wants) = parsed else {
        assert!(parsed.is_ok());
        return;
    };

    assert_eq!(wants.requests.len(), 2);
    assert_eq!(wants.requests[0].id, "b");
    assert_eq!(wants.requests[1].id, "a");

    let expected_caps: BTreeSet<String> = [
        "players",
        "time.tick",
        "loc.watch",
        "chat.say",
        "time.now",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(wants.caps(), expected_caps);
}
