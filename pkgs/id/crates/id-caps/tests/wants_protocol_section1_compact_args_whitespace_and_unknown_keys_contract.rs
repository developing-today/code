//! Contract tests pinning `WANTS_PROTOCOL.md` Section 1 (`Document Schema (parse_wants)`):
//! - Compact re-serialized `args` size limit (`MAX_ARGS_BYTES`): input whitespace does not count
//!   against `MAX_ARGS_BYTES`, while compact `MAX_ARGS_BYTES + 1` is rejected
//! - Unknown top-level and per-request keys are silently ignored, while duplicate keys anywhere
//!   (top-level, request object, or nested `args`) are rejected
//! - Post-dedup `MAX_TICK_INTERVALS` and `MAX_LOC_WATCHES` boundaries, canonicalization via
//!   `Subscription::spec()`, and `Subscription::Unknown` non-counting for invalid specs
//! - Input-order preservation in `Wants.requests` and `Wants::caps()` union semantics

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    parse_wants,
};

#[test]
fn compact_args_limit_ignores_input_whitespace_but_enforces_exact_compact_ceiling() {
    let overhead = r#"{"a":""}"#.len();
    let exact_val = "v".repeat(MAX_ARGS_BYTES - overhead);
    let spaces = " ".repeat(MAX_ARGS_BYTES);
    let doc_with_whitespace = format!(
        r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{{spaces}"a":{spaces}"{exact_val}"{spaces}}}}}]}}"#
    );
    let parsed = parse_wants(&doc_with_whitespace).expect("whitespace inside args must be allowed");
    assert_eq!(parsed.requests.len(), 1);
    let compact = serde_json::to_vec(&parsed.requests[0].args).expect("serialize args");
    assert_eq!(compact.len(), MAX_ARGS_BYTES);

    let over_val = "v".repeat(MAX_ARGS_BYTES - overhead + 1);
    let doc_over =
        format!(r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{"a":"{over_val}"}}}}]}}"#);
    assert!(parse_wants(&doc_over).is_err());
}

#[test]
fn unknown_keys_are_ignored_while_duplicate_keys_anywhere_are_rejected() {
    let doc = r#"{
        "v": 1,
        "extra_top_level": {"ignored": true},
        "subscribe": ["players"],
        "requests": [
            {
                "id": "r0",
                "cap": "chat.say",
                "args": {"text": "hi"},
                "extra_request_field": [1, 2, 3]
            }
        ]
    }"#;
    let parsed = parse_wants(doc).expect("unknown keys should be silently ignored");
    assert_eq!(parsed.requests.len(), 1);
    assert_eq!(parsed.requests[0].id, "r0");

    for dup_doc in [
        r#"{"v":1,"v":1}"#,
        r#"{"subscribe":["players"],"subscribe":["players"]}"#,
        r#"{"requests":[{"id":"r0","id":"r0","cap":"chat.say"}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":{"k":1,"k":2}}]}"#,
    ] {
        assert!(
            parse_wants(dup_doc).is_err(),
            "duplicate key must fail: {dup_doc}"
        );
    }
}

#[test]
fn post_dedup_tick_and_loc_watch_limits_and_unknown_non_counting() {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let doc = r#"{
        "subscribe": [
            "time.tick:100",
            "time.tick:00100",
            "time.tick:+100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:0",
            "time.tick:abc",
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:05000",
            "loc.watch:+5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:4999",
            "loc.watch:bad"
        ]
    }"#;
    let parsed = parse_wants(doc).expect("4 canonical ticks + 4 canonical watches + unknowns ok");
    assert!(parsed.subscribe.contains(&Subscription::Tick(100)));
    assert!(parsed.subscribe.contains(&Subscription::LocWatch(5_000)));
    assert_eq!(Subscription::Tick(100).spec(), "time.tick:100");
    assert_eq!(Subscription::LocWatch(5_000).spec(), "loc.watch:5000");
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown("time.tick:0".to_owned()))
    );
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
    );

    let five_ticks = r#"{"subscribe":["time.tick:100","time.tick:200","time.tick:300","time.tick:400","time.tick:500"]}"#;
    assert!(parse_wants(five_ticks).is_err());

    let five_watches = r#"{"subscribe":["loc.watch","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    assert!(parse_wants(five_watches).is_err());
}

#[test]
fn requests_preserve_input_order_and_caps_union_includes_unknown_subs() {
    let doc = r#"{
        "subscribe": ["players", "time.tick:500", "loc.watch", "custom.event"],
        "requests": [
            {"id": "third", "cap": "kv.get"},
            {"id": "first", "cap": "chat.say"},
            {"id": "second", "cap": "kv.get"}
        ]
    }"#;
    let parsed = parse_wants(doc).expect("valid wants document");
    let ids: Vec<&str> = parsed.requests.iter().map(|req| req.id.as_str()).collect();
    assert_eq!(ids, vec!["third", "first", "second"]);

    let expected_caps = BTreeSet::from([
        "players".to_owned(),
        "time.tick".to_owned(),
        "loc.watch".to_owned(),
        "custom.event".to_owned(),
        "kv.get".to_owned(),
        "chat.say".to_owned(),
    ]);
    assert_eq!(parsed.caps(), expected_caps);
}
