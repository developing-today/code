//! Contract tests pinning `WANTS_PROTOCOL.md` §1 (`parse_wants` independent
//! `MAX_TICK_INTERVALS` vs `MAX_LOC_WATCHES` budgets and precedence, exact
//! `subscribe` and `requests` field-validation error diagnostics, `MAX_NAME_BYTES`
//! exact 1-byte / 64-byte / 65-byte boundaries, and `Wants::caps()` union
//! deduplication) against `id_caps::world_caps`.

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::world_caps::{
    MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, WANTS_VERSION,
    parse_wants,
};

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn tick_and_loc_watch_budgets_are_independent_and_tick_limit_is_checked_first()
-> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);

    // 4 ticks + 4 loc.watch + players + unknown all succeed together.
    let mut subs: Vec<String> = vec!["players".to_owned(), "custom.sub".to_owned()];
    for idx in 0..MAX_TICK_INTERVALS {
        subs.push(format!("time.tick:{}", (idx + 1) * 500));
    }
    for idx in 0..MAX_LOC_WATCHES {
        let interval = MIN_LOC_WATCH_INTERVAL_MS + u64::try_from(idx)? * 1_000;
        subs.push(format!("loc.watch:{interval}"));
    }
    let full_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": subs,
    }))?;
    let wants = parse_wants(&full_doc)?;
    assert_eq!(
        wants.subscribe.len(),
        2 + MAX_TICK_INTERVALS + MAX_LOC_WATCHES
    );

    // 5th tick fails with exact tick-limit diagnostic.
    let mut over_ticks = subs.clone();
    over_ticks.push("time.tick:9999".to_owned());
    let over_ticks_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": over_ticks,
    }))?;
    let err = match parse_wants(&over_ticks_doc) {
        Ok(_) => return Err("expected 5th tick interval to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err:#}").contains("at most 4 tick intervals"),
        "unexpected tick limit error: {err:#}"
    );

    // 5th loc.watch fails with exact location-watch diagnostic.
    let mut over_loc = subs.clone();
    over_loc.push("loc.watch:99999".to_owned());
    let over_loc_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": over_loc,
    }))?;
    let err = match parse_wants(&over_loc_doc) {
        Ok(_) => return Err("expected 5th loc.watch interval to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err:#}").contains("at most 4 location watches"),
        "unexpected loc.watch limit error: {err:#}"
    );

    // When both budgets are exceeded simultaneously, tick limit is checked first.
    let mut over_both = subs;
    over_both.push("time.tick:9999".to_owned());
    over_both.push("loc.watch:99999".to_owned());
    let over_both_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": over_both,
    }))?;
    let err = match parse_wants(&over_both_doc) {
        Ok(_) => return Err("expected simultaneous budget overflow to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err:#}").contains("at most 4 tick intervals"),
        "expected tick limit error before loc.watch limit, got: {err:#}"
    );
    Ok(())
}

#[test]
fn subscribe_and_requests_field_diagnostics_and_name_byte_boundaries() -> Result<(), Box<dyn Error>>
{
    assert_eq!(MAX_NAME_BYTES, 64);

    let cases = [
        (r#"{"subscribe":null}"#, "wants.subscribe must be an array"),
        (
            r#"{"subscribe":"players"}"#,
            "wants.subscribe must be an array",
        ),
        (
            r#"{"subscribe":[123]}"#,
            "wants.subscribe entries must be strings",
        ),
        (
            r#"{"subscribe":[null]}"#,
            "wants.subscribe entries must be strings",
        ),
        (
            r#"{"subscribe":[""]}"#,
            "subscription spec must be 1 to 64 bytes",
        ),
        (r#"{"requests":null}"#, "wants.requests must be an array"),
        (r#"{"requests":{}}"#, "wants.requests must be an array"),
        (r#"{"requests":[null]}"#, "a request must be an object"),
        (r#"{"requests":["r0"]}"#, "a request must be an object"),
        (
            r#"{"requests":[{"cap":"chat.say"}]}"#,
            "a request needs a string id",
        ),
        (
            r#"{"requests":[{"id":1,"cap":"chat.say"}]}"#,
            "a request needs a string id",
        ),
        (
            r#"{"requests":[{"id":"r0"}]}"#,
            "a request needs a string cap",
        ),
        (
            r#"{"requests":[{"id":"r0","cap":true}]}"#,
            "a request needs a string cap",
        ),
        (
            r#"{"requests":[{"id":"","cap":"chat.say"}]}"#,
            "request id must be 1 to 64 bytes without control characters",
        ),
        (
            r#"{"requests":[{"id":"a\tb","cap":"chat.say"}]}"#,
            "request id must be 1 to 64 bytes without control characters",
        ),
        (
            r#"{"requests":[{"id":"a\u007fb","cap":"chat.say"}]}"#,
            "request id must be 1 to 64 bytes without control characters",
        ),
        (
            r#"{"requests":[{"id":"r0","cap":""}]}"#,
            "request cap must be 1 to 64 bytes",
        ),
    ];

    for (doc, expected) in cases {
        let err = match parse_wants(doc) {
            Ok(_) => return Err(format!("expected invalid doc {doc} to fail").into()),
            Err(err) => err,
        };
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains(expected),
            "expected {expected:?} for {doc}, got: {rendered}"
        );
    }

    // Exact 1-byte and 64-byte values succeed for subscribe, id (including printable space), and cap.
    let exact_64 = "a".repeat(MAX_NAME_BYTES);
    let valid_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": ["x", exact_64],
        "requests": [
            {"id": " ", "cap": "x"},
            {"id": exact_64, "cap": exact_64}
        ]
    }))?;
    let wants = parse_wants(&valid_doc)?;
    assert_eq!(wants.subscribe.len(), 2);
    assert_eq!(wants.requests.len(), 2);

    // 65-byte values fail for subscribe, id, and cap.
    let over_65 = "a".repeat(MAX_NAME_BYTES + 1);
    for (doc, expected) in [
        (
            serde_json::to_string(&serde_json::json!({"subscribe": [over_65]}))?,
            "subscription spec must be 1 to 64 bytes",
        ),
        (
            serde_json::to_string(
                &serde_json::json!({"requests": [{"id": over_65, "cap": "chat.say"}]}),
            )?,
            "request id must be 1 to 64 bytes without control characters",
        ),
        (
            serde_json::to_string(
                &serde_json::json!({"requests": [{"id": "r0", "cap": over_65}]}),
            )?,
            "request cap must be 1 to 64 bytes",
        ),
    ] {
        let err = match parse_wants(&doc) {
            Ok(_) => return Err(format!("expected 65-byte field to fail ({expected})").into()),
            Err(err) => err,
        };
        assert!(
            format!("{err:#}").contains(expected),
            "expected {expected:?}, got: {err:#}"
        );
    }
    Ok(())
}

#[test]
fn wants_caps_deduplicates_across_subscriptions_requests_and_unknown_specs()
-> Result<(), Box<dyn Error>> {
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "players",
            "time.tick:500",
            "time.tick:1000",
            "loc.watch",
            "loc.watch:10000",
            "loc.watch:100"
        ],
        "requests": [
            {"id": "r0", "cap": "players"},
            {"id": "r1", "cap": "time.tick"},
            {"id": "r2", "cap": "chat.say"}
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert_eq!(
        wants.caps(),
        string_set(&[
            "chat.say",
            "loc.watch",
            "loc.watch:100",
            "players",
            "time.tick",
        ])
    );
    Ok(())
}
