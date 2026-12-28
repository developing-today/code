//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`## 1. Document Schema (parse_wants)`):
//! `Wants::caps()` union across subscriptions and requests, canonical deduplication of
//! `time.tick` and `loc.watch` specs with leading zeros/plus, compact `MAX_ARGS_BYTES`
//! enforcement independent of raw whitespace, unknown-key tolerance, and duplicate-key rejection.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    Wants, parse_wants,
};

#[test]
fn wants_caps_unions_subscriptions_and_requests_without_duplicates() {
    let empty = parse_wants("{}");
    assert_eq!(empty.ok(), Some(Wants::default()));

    let doc = r#"{
        "v": 1,
        "extra_top_key": true,
        "subscribe": [
            "players",
            "time.tick:1000",
            "loc.watch",
            "custom.sub"
        ],
        "requests": [
            { "id": "r1", "cap": "chat.say", "args": { "text": "hi" }, "extra_req_key": 9 },
            { "id": "r2", "cap": "time.tick" }
        ]
    }"#;
    let parsed = parse_wants(doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(
            wants.caps(),
            BTreeSet::from([
                "chat.say".to_owned(),
                "custom.sub".to_owned(),
                "loc.watch".to_owned(),
                "players".to_owned(),
                "time.tick".to_owned(),
            ])
        );
        assert_eq!(wants.requests.len(), 2);
        assert_eq!(wants.requests[0].id, "r1");
        assert_eq!(wants.requests[1].id, "r2");
        assert_eq!(wants.requests[1].args, serde_json::Value::Null);
    }
}

#[test]
fn tick_and_loc_watch_canonical_dedup_runs_before_distinct_limits() {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let tick_doc = r#"{
        "subscribe": [
            "time.tick:500", "time.tick:00500", "time.tick:+500",
            "time.tick:1000", "time.tick:01000",
            "time.tick:2000",
            "time.tick:4000",
            "time.tick:0"
        ]
    }"#;
    let parsed_ticks = parse_wants(tick_doc);
    assert!(parsed_ticks.is_ok());
    if let Ok(wants) = parsed_ticks {
        assert!(wants.subscribe.contains(&Subscription::Tick(500)));
        assert_eq!(
            Subscription::parse("time.tick:00500").spec(),
            "time.tick:500"
        );
        assert_eq!(
            Subscription::parse("time.tick:+500").spec(),
            "time.tick:500"
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("time.tick:0".to_owned()))
        );
        assert_eq!(wants.subscribe.len(), 5);
    }

    let five_ticks =
        r#"{"subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"]}"#;
    assert!(parse_wants(five_ticks).is_err());

    let loc_doc = r#"{
        "subscribe": [
            "loc.watch", "loc.watch:5000", "loc.watch:005000", "loc.watch:+5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:4999",
            "loc.watch_extra"
        ]
    }"#;
    let parsed_loc = parse_wants(loc_doc);
    assert!(parsed_loc.is_ok());
    if let Ok(wants) = parsed_loc {
        assert!(
            wants
                .subscribe
                .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
        );
        assert_eq!(Subscription::parse("loc.watch").spec(), "loc.watch:5000");
        assert_eq!(
            Subscription::parse("loc.watch:+5000").spec(),
            "loc.watch:5000"
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch_extra".to_owned()))
        );
        assert_eq!(wants.subscribe.len(), 6);
    }

    let five_locs = r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    assert!(parse_wants(five_locs).is_err());
}

#[test]
fn compact_args_budget_ignores_raw_whitespace_and_rejects_duplicate_keys() {
    let spaces = " ".repeat(MAX_ARGS_BYTES + 256);
    let padded_doc =
        format!(r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{{spaces}"k":"v"}}}}]}}"#);
    assert!(parse_wants(&padded_doc).is_ok());

    // Compact `{"k":"..."}` has 8 bytes of framing around the string payload.
    let at_limit_val = "x".repeat(MAX_ARGS_BYTES - 8);
    let at_limit_doc =
        format!(r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{"k":"{at_limit_val}"}}}}]}}"#);
    assert!(parse_wants(&at_limit_doc).is_ok());

    let over_limit_val = "x".repeat(MAX_ARGS_BYTES - 7);
    let over_limit_doc = format!(
        r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{"k":"{over_limit_val}"}}}}]}}"#
    );
    assert!(parse_wants(&over_limit_doc).is_err());

    let dup_top = r#"{"v":1,"v":1}"#;
    assert!(parse_wants(dup_top).is_err());

    let dup_nested = r#"{"requests":[{"id":"r1","cap":"kv.set","args":{"k":"a","k":"b"}}]}"#;
    assert!(parse_wants(dup_nested).is_err());
}
