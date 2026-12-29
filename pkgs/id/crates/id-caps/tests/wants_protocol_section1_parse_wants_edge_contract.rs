//! Section 1 (`Document Schema (parse_wants)`) edge-case contract tests binding
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Covers Section 1 parsing edge cases not already exercised by
//! `wants_protocol_schema_contract.rs`:
//! - malformed `time.tick:*` and `loc.watch*` specs parsing as
//!   `Subscription::Unknown(spec)` without consuming `MAX_TICK_INTERVALS` or
//!   `MAX_LOC_WATCHES` budgets,
//! - `parse_loc_watch_interval_ms` canonicalization and `bad_args` advisory
//!   reasons,
//! - type-mismatch and missing-field rejections on `subscribe`, `requests`, and
//!   float `v: 1.0`,
//! - UTF-8 byte-length bounds (`MAX_NAME_BYTES`) vs character counts and
//!   DEL/C1 control-character rejection in `request.id`,
//! - unknown-key tolerance vs duplicate-key rejection, pre-dedup
//!   `MAX_WANTS_ENTRIES` vs post-dedup interval caps, leading-zero tick
//!   canonicalization, `Wants::caps()` cross-section deduplication, and
//!   `CapLedger::decide` handling of `Subscription::Unknown`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, WANTS_VERSION,
    parse_loc_watch_interval_ms, parse_wants,
};
use serde_json::json;

#[test]
fn malformed_tick_and_loc_watch_specs_parse_as_unknown_and_do_not_consume_interval_budgets()
-> Result<(), String> {
    let bad_ticks = [
        "time.tick:0",
        "time.tick:",
        "time.tick:abc",
        "time.tick:-5",
        "time.tick:18446744073709551616",
    ];
    for spec in bad_ticks {
        let parsed = Subscription::parse(spec);
        assert_eq!(parsed, Subscription::Unknown(String::from(spec)));
        assert_eq!(parsed.cap(), spec);
        assert_eq!(parsed.spec(), spec);
    }

    let sub_floor = format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS - 1);
    let bad_locs = [
        sub_floor.as_str(),
        "loc.watch:0",
        "loc.watch:",
        "loc.watch:abc",
        "loc.watch.extra",
    ];
    for spec in bad_locs {
        let parsed = Subscription::parse(spec);
        assert_eq!(parsed, Subscription::Unknown(String::from(spec)));
        assert_eq!(parsed.cap(), spec);
        assert_eq!(parsed.spec(), spec);
    }

    // Full valid tick & loc.watch budgets plus malformed variants must still parse cleanly,
    // because malformed specs become Subscription::Unknown and do not count toward either cap.
    let mut subs: Vec<String> = (1..=MAX_TICK_INTERVALS)
        .map(|i| format!("time.tick:{}", i * 1000))
        .collect();
    for i in 0..MAX_LOC_WATCHES {
        let step = u64::try_from(i).map_err(|err| format!("index overflow: {err}"))?;
        subs.push(format!(
            "loc.watch:{}",
            MIN_LOC_WATCH_INTERVAL_MS + step * 1000
        ));
    }
    subs.extend(bad_ticks.iter().map(|s| String::from(*s)));
    subs.extend(bad_locs.iter().map(|s| String::from(*s)));

    let doc = json!({ "v": WANTS_VERSION, "subscribe": subs }).to_string();
    let wants = parse_wants(&doc).map_err(|err| format!("expected valid parse: {err}"))?;
    assert_eq!(
        wants.subscribe.len(),
        MAX_TICK_INTERVALS + MAX_LOC_WATCHES + bad_ticks.len() + bad_locs.len()
    );
    Ok(())
}

#[test]
fn parse_loc_watch_interval_ms_enforces_floor_canonicalization_and_bad_args_reasons() {
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms(&format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}")),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:15000"), Ok(15_000));

    for foreign in ["players", "loc.watch.extra", "loc.watch/5000"] {
        let err = parse_loc_watch_interval_ms(foreign);
        assert_eq!(
            err,
            Err(CapError::bad_args_with("not a loc.watch spec")),
            "expected foreign loc.watch error for {foreign}"
        );
    }

    for non_numeric in ["loc.watch:", "loc.watch:abc", "loc.watch:-5"] {
        let err = parse_loc_watch_interval_ms(non_numeric);
        assert_eq!(
            err,
            Err(CapError::bad_args_with(
                "loc.watch interval is not a number"
            )),
            "expected non-numeric loc.watch error for {non_numeric}"
        );
    }

    let sub_floor = format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS - 1);
    for below in ["loc.watch:0", "loc.watch:1", sub_floor.as_str()] {
        let err = parse_loc_watch_interval_ms(below);
        assert_eq!(
            err,
            Err(CapError::bad_args_with(
                "loc.watch interval below the floor"
            )),
            "expected below-floor loc.watch error for {below}"
        );
    }
}

#[test]
fn subscribe_and_requests_reject_non_array_non_string_non_object_and_missing_fields() {
    let invalid_docs = [
        // Float 1.0 fails as_u64() check for WANTS_VERSION = 1.
        r#"{"v":1.0}"#,
        // subscribe must be an array of strings.
        r#"{"subscribe":null}"#,
        r#"{"subscribe":{}}"#,
        r#"{"subscribe":"players"}"#,
        r#"{"subscribe":1}"#,
        r#"{"subscribe":true}"#,
        r#"{"subscribe":[1]}"#,
        r#"{"subscribe":[null]}"#,
        r#"{"subscribe":[{}]}"#,
        r#"{"subscribe":[true]}"#,
        r#"{"subscribe":[[]]}"#,
        // requests must be an array of objects with required string id and cap.
        r#"{"requests":null}"#,
        r#"{"requests":{}}"#,
        r#"{"requests":"r0"}"#,
        r#"{"requests":1}"#,
        r#"{"requests":true}"#,
        r#"{"requests":["r0"]}"#,
        r#"{"requests":[1]}"#,
        r#"{"requests":[null]}"#,
        r#"{"requests":[true]}"#,
        r#"{"requests":[[]]}"#,
        r#"{"requests":[{"cap":"time.now"}]}"#,
        r#"{"requests":[{"id":1,"cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"r0"}]}"#,
        r#"{"requests":[{"id":"r0","cap":42}]}"#,
    ];

    for bad in invalid_docs {
        assert!(
            parse_wants(bad).is_err(),
            "malformed document {bad} must be rejected"
        );
    }
}

#[test]
fn utf8_byte_length_bounds_and_c1_control_characters_in_request_id() {
    // 16 four-byte UTF-8 characters = 64 bytes (exact MAX_NAME_BYTES).
    let exact_utf8 = "🦀".repeat(MAX_NAME_BYTES / 4);
    assert_eq!(exact_utf8.len(), MAX_NAME_BYTES);
    let ok_doc = json!({
        "v": WANTS_VERSION,
        "subscribe": [exact_utf8],
        "requests": [{ "id": exact_utf8, "cap": exact_utf8 }]
    })
    .to_string();
    assert!(parse_wants(&ok_doc).is_ok());

    // 17 four-byte UTF-8 characters = 68 bytes (> MAX_NAME_BYTES).
    let over_utf8 = "🦀".repeat(MAX_NAME_BYTES / 4 + 1);
    assert!(over_utf8.len() > MAX_NAME_BYTES);
    for bad_doc in [
        json!({ "subscribe": [over_utf8] }).to_string(),
        json!({ "requests": [{ "id": over_utf8, "cap": "time.now" }] }).to_string(),
        json!({ "requests": [{ "id": "r0", "cap": over_utf8 }] }).to_string(),
    ] {
        assert!(
            parse_wants(&bad_doc).is_err(),
            "UTF-8 byte-length overflow must be rejected: {bad_doc}"
        );
    }

    // ASCII DEL (U+007F) and Unicode C1 control (U+0085) are rejected in request.id.
    for bad_id in ["r\u{007f}0", "r\u{0085}0", "r\u{001b}0"] {
        let doc = json!({
            "requests": [{ "id": bad_id, "cap": "time.now" }]
        })
        .to_string();
        assert!(
            parse_wants(&doc).is_err(),
            "control character in request.id must be rejected: {bad_id:?}"
        );
    }
}

#[test]
fn unknown_extra_keys_tolerated_unless_duplicated_and_dedup_precedes_interval_caps()
-> Result<(), String> {
    // Unknown extra fields without duplicate keys are ignored by parse_wants.
    let with_extra = r#"{
        "v": 1,
        "extra_top": true,
        "requests": [{ "id": "r0", "cap": "time.now", "extra_req": 123 }]
    }"#;
    let parsed = parse_wants(with_extra).map_err(|err| format!("extra keys rejected: {err}"))?;
    assert_eq!(parsed.requests.len(), 1);
    assert_eq!(parsed.requests[0].id, "r0");

    // Duplicate unknown keys are still rejected at parse time.
    let dup_extra = r#"{"v":1,"extra":1,"extra":2}"#;
    assert!(parse_wants(dup_extra).is_err());

    // MAX_WANTS_ENTRIES duplicate time.tick entries deduplicate to 1 distinct interval.
    let dup_ticks: Vec<&str> = vec!["time.tick:1000"; MAX_WANTS_ENTRIES];
    let parsed_ticks = parse_wants(&json!({ "subscribe": dup_ticks }).to_string())
        .map_err(|err| format!("deduped ticks rejected: {err}"))?;
    assert_eq!(parsed_ticks.subscribe.len(), 1);
    assert!(parsed_ticks.subscribe.contains(&Subscription::Tick(1000)));

    // Leading-zero tick interval canonicalizes and deduplicates with standard form.
    let leading_zero = parse_wants(r#"{"subscribe":["time.tick:001000","time.tick:1000"]}"#)
        .map_err(|err| format!("leading-zero tick rejected: {err}"))?;
    assert_eq!(leading_zero.subscribe.len(), 1);
    assert!(leading_zero.subscribe.contains(&Subscription::Tick(1000)));

    // Mixed bare "loc.watch" and explicit "loc.watch:5000" up to MAX_WANTS_ENTRIES deduplicate to 1.
    let explicit_floor = format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}");
    let mixed_locs: Vec<&str> = (0..MAX_WANTS_ENTRIES)
        .map(|i| {
            if i % 2 == 0 {
                "loc.watch"
            } else {
                explicit_floor.as_str()
            }
        })
        .collect();
    let parsed_locs = parse_wants(&json!({ "subscribe": mixed_locs }).to_string())
        .map_err(|err| format!("deduped loc.watch rejected: {err}"))?;
    assert_eq!(parsed_locs.subscribe.len(), 1);
    assert!(
        parsed_locs
            .subscribe
            .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
    );
    Ok(())
}

#[test]
fn unknown_subscriptions_flow_to_cap_ledger_decide_and_wants_caps_deduplicates()
-> Result<(), String> {
    let doc = json!({
        "v": WANTS_VERSION,
        "subscribe": [
            "players",
            "time.tick:1000",
            "time.tick:2000",
            "loc.watch",
            "custom.unknown.sub"
        ],
        "requests": [
            { "id": "r0", "cap": "players" },
            { "id": "r1", "cap": "chat.say", "args": { "text": "hi" } }
        ]
    })
    .to_string();
    let wants = parse_wants(&doc).map_err(|err| format!("valid doc rejected: {err}"))?;

    let expected_caps: BTreeSet<String> = [
        "players",
        "time.tick",
        "loc.watch",
        "custom.unknown.sub",
        "chat.say",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(wants.caps(), expected_caps);

    let unknown = Subscription::Unknown(String::from("custom.unknown.sub"));
    assert!(wants.subscribe.contains(&unknown));

    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(
        ledger.decide(unknown.cap()),
        Decision::Deny(CapError::unknown())
    );
    Ok(())
}
