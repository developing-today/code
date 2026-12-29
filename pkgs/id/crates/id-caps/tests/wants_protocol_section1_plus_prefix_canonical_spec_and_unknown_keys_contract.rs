//! Contract tests for `WANTS_PROTOCOL.md` §1 ("Wants Document Schema"):
//! - Leading-zero and leading-`+` canonicalization and deduplication for `time.tick` and `loc.watch`
//! - Silent ignoring of unknown top-level and per-request keys combined with duplicate-key rejection
//! - Compact re-serialized `args` byte budget (`MAX_ARGS_BYTES`) independent of raw input whitespace
//! - Control-character rejection asymmetry (`request.id` vs `subscribe` spec and `request.cap`)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_NAME_BYTES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn leading_plus_and_zeros_deduplicate_and_canonicalize_tick_and_loc_watch() -> TestResult {
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:+00500",
            "time.tick:00500",
            "time.tick:500",
            "loc.watch",
            "loc.watch:+05000",
            "loc.watch:005000"
        ]
    }"#;
    let parsed = parse_wants(doc)?;
    assert_eq!(parsed.subscribe.len(), 2);

    let tick = Subscription::Tick(500);
    let watch = Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS);
    assert!(parsed.subscribe.contains(&tick));
    assert!(parsed.subscribe.contains(&watch));
    assert_eq!(tick.spec(), "time.tick:500");
    assert_eq!(tick.cap(), "time.tick");
    assert_eq!(
        watch.spec(),
        format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}")
    );
    assert_eq!(watch.cap(), "loc.watch");
    Ok(())
}

#[test]
fn unknown_top_level_and_request_keys_are_ignored_but_duplicate_keys_still_fail() -> TestResult {
    let doc = r#"{
        "v": 1,
        "extra_top": {"nested": [1, 2, 3]},
        "subscribe": ["players"],
        "requests": [
            {
                "id": "r0",
                "cap": "time.now",
                "args": null,
                "extra_req_field": "ignored"
            }
        ]
    }"#;
    let parsed = parse_wants(doc)?;
    assert_eq!(parsed.subscribe.len(), 1);
    assert_eq!(parsed.requests.len(), 1);
    assert_eq!(parsed.requests[0].id, "r0");
    assert_eq!(parsed.requests[0].cap, "time.now");
    assert!(parsed.requests[0].args.is_null());

    // Even inside an otherwise-ignored top-level field, duplicate keys are rejected at JSON parse time.
    let dup_in_extra = r#"{
        "v": 1,
        "extra_top": {"k": 1, "k": 2}
    }"#;
    let Err(err) = parse_wants(dup_in_extra) else {
        return Err("expected duplicate key in unknown top-level object to fail".into());
    };
    assert!(
        err.to_string().contains("wants is not JSON"),
        "unexpected duplicate-key diagnostic: {err}"
    );
    Ok(())
}

#[test]
fn request_args_budget_measures_compact_serialization_not_input_whitespace() -> TestResult {
    assert_eq!(MAX_ARGS_BYTES, 8_192);

    // Compact `{"a":"x"}` is 9 bytes, while whitespace padding pushes raw input past MAX_ARGS_BYTES.
    let pad = " ".repeat(MAX_ARGS_BYTES + 128);
    let whitespace_heavy = format!(
        r#"{{"v":1,"requests":[{{"id":"r0","cap":"chat.say","args":{{{pad}"a":{pad}"x"{pad}}}}}]}}"#
    );
    let parsed = parse_wants(&whitespace_heavy)?;
    assert_eq!(parsed.requests.len(), 1);
    assert_eq!(parsed.requests[0].args, serde_json::json!({"a": "x"}));

    // Compact `{"k":"..."}` of exact MAX_ARGS_BYTES succeeds; +1 byte fails.
    let overhead = r#"{"k":""}"#.len();
    let exact_val = "x".repeat(MAX_ARGS_BYTES - overhead);
    let exact_doc = format!(
        r#"{{"v":1,"requests":[{{"id":"r0","cap":"chat.say","args":{{"k":"{exact_val}"}}}}]}}"#
    );
    let parsed_exact = parse_wants(&exact_doc)?;
    assert_eq!(parsed_exact.requests.len(), 1);

    let over_val = "x".repeat(MAX_ARGS_BYTES - overhead + 1);
    let over_doc = format!(
        r#"{{"v":1,"requests":[{{"id":"r0","cap":"chat.say","args":{{"k":"{over_val}"}}}}]}}"#
    );
    let Err(err) = parse_wants(&over_doc) else {
        return Err("expected compact args exceeding MAX_ARGS_BYTES to fail".into());
    };
    assert!(
        err.to_string()
            .contains(&format!("request args exceed {MAX_ARGS_BYTES} bytes")),
        "unexpected args-size diagnostic: {err}"
    );
    Ok(())
}

#[test]
fn control_chars_rejected_in_request_id_but_accepted_in_subscribe_and_cap() -> TestResult {
    assert_eq!(MAX_NAME_BYTES, 64);

    let accepted = r#"{
        "v": 1,
        "subscribe": ["sub\twith\nctrl"],
        "requests": [{"id": "clean-id", "cap": "cap\twith\nctrl"}]
    }"#;
    let parsed = parse_wants(accepted)?;
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown("sub\twith\nctrl".to_owned()))
    );
    assert_eq!(parsed.requests[0].cap, "cap\twith\nctrl");

    let bad_id = r#"{
        "v": 1,
        "requests": [{"id": "bad\nid", "cap": "time.now"}]
    }"#;
    let Err(err) = parse_wants(bad_id) else {
        return Err("expected request id with newline to fail".into());
    };
    assert!(
        err.to_string().contains("without control characters"),
        "unexpected control-char diagnostic: {err}"
    );
    Ok(())
}
