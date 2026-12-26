//! Contract tests pinning `WANTS_PROTOCOL.md` Section 1
//! (`## 1. Document Schema (parse_wants)`) ordering, canonicalization, and
//! re-serialization invariants against `id_caps::world_caps::parse_wants`:
//!
//! 1. Post-`requests` interval-limit validation precedence: `parse_wants`
//!    validates `wants.requests` before enforcing `MAX_TICK_INTERVALS` and
//!    `MAX_LOC_WATCHES`, and checks `MAX_TICK_INTERVALS` before
//!    `MAX_LOC_WATCHES` when both interval budgets are exceeded.
//! 2. `Subscription` `Ord` canonical iteration order inside `wants.subscribe`
//!    (`Players < Tick(ms ascending numeric u64) < LocWatch(ms ascending
//!    numeric u64) < Unknown(lexicographic)`) independent of input array order,
//!    with leading-zero and leading-`+` canonicalization via `Subscription::spec()`.
//! 3. Compact re-serialized `request.args` bound (`serde_json::to_vec(&args)`):
//!    pretty-printed / whitespace-padded `args` whose raw input substring
//!    exceeds `MAX_ARGS_BYTES` still passes when its compact serialization is
//!    within `MAX_ARGS_BYTES`, while compact `MAX_ARGS_BYTES + 1` fails with
//!    `"request args exceed {MAX_ARGS_BYTES} bytes"`.
//! 4. `u64::MAX` vs `u64::MAX + 1` overflow and whitespace-padded interval
//!    parsing in `Subscription::parse`, plus `Wants::caps()` reporting literal
//!    specs for `Subscription::Unknown` without consuming interval budgets.
//!
//! Refs #838, Refs #2341, Refs #7621, Refs #7929.

use std::collections::BTreeSet;
use std::fmt::Debug;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    parse_wants,
};

fn check_eq<T: PartialEq + Debug>(actual: &T, expected: &T, context: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn check_true(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn expect_err_contains(doc: &str, expected_substr: &str, context: &str) -> Result<(), String> {
    match parse_wants(doc) {
        Ok(parsed) => Err(format!(
            "{context}: expected error containing {expected_substr:?}, got Ok({parsed:?})"
        )),
        Err(err) => {
            let rendered = format!("{err:#}");
            check_true(
                rendered.contains(expected_substr),
                &format!(
                    "{context}: expected error containing {expected_substr:?}, got {rendered:?}"
                ),
            )
        }
    }
}

#[test]
fn section_1_requests_validation_precedes_tick_and_loc_watch_interval_caps() -> Result<(), String> {
    // 5 distinct tick intervals (> MAX_TICK_INTERVALS = 4) AND 5 distinct loc.watch
    // intervals (> MAX_LOC_WATCHES = 4), paired with malformed `requests`.
    let over_both_with_bad_requests_type = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100", "time.tick:200", "time.tick:300", "time.tick:400", "time.tick:500",
            "loc.watch:5000", "loc.watch:6000", "loc.watch:7000", "loc.watch:8000", "loc.watch:9000"
        ],
        "requests": "not-an-array"
    }"#;
    expect_err_contains(
        over_both_with_bad_requests_type,
        "wants.requests must be an array",
        "requests array check precedes interval caps",
    )?;

    let over_both_with_dup_request_id = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100", "time.tick:200", "time.tick:300", "time.tick:400", "time.tick:500",
            "loc.watch:5000", "loc.watch:6000", "loc.watch:7000", "loc.watch:8000", "loc.watch:9000"
        ],
        "requests": [
            {"id": "dup", "cap": "time.now"},
            {"id": "dup", "cap": "random.u64"}
        ]
    }"#;
    expect_err_contains(
        over_both_with_dup_request_id,
        "duplicate request id",
        "duplicate request id precedes interval caps",
    )?;

    let over_both_with_non_object_args = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100", "time.tick:200", "time.tick:300", "time.tick:400", "time.tick:500",
            "loc.watch:5000", "loc.watch:6000", "loc.watch:7000", "loc.watch:8000", "loc.watch:9000"
        ],
        "requests": [
            {"id": "r1", "cap": "time.now", "args": [1, 2, 3]}
        ]
    }"#;
    expect_err_contains(
        over_both_with_non_object_args,
        "request args must be a JSON object or null, not an array",
        "request args type check precedes interval caps",
    )?;

    // With valid requests, exceeding both budgets reports tick cap BEFORE loc.watch cap.
    let over_both_valid_requests = r#"{
        "v": 1,
        "subscribe": [
            "loc.watch:5000", "loc.watch:6000", "loc.watch:7000", "loc.watch:8000", "loc.watch:9000",
            "time.tick:100", "time.tick:200", "time.tick:300", "time.tick:400", "time.tick:500"
        ],
        "requests": [{"id": "r1", "cap": "time.now"}]
    }"#;
    expect_err_contains(
        over_both_valid_requests,
        &format!("at most {MAX_TICK_INTERVALS} tick intervals"),
        "tick cap precedes loc.watch cap",
    )?;

    // Within tick budget (4) but over loc.watch budget (5) reports loc.watch cap.
    let over_loc_watch_only = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100", "time.tick:200", "time.tick:300", "time.tick:400",
            "loc.watch:5000", "loc.watch:6000", "loc.watch:7000", "loc.watch:8000", "loc.watch:9000"
        ]
    }"#;
    expect_err_contains(
        over_loc_watch_only,
        &format!("at most {MAX_LOC_WATCHES} location watches"),
        "loc.watch cap reported when ticks within budget",
    )?;

    Ok(())
}

#[test]
fn section_1_subscription_canonical_ord_is_variant_and_numeric_ascending() -> Result<(), String> {
    // Deliberately scrambled order with numeric vs lexicographic traps (9 vs 100,
    // 5000 vs 10000) and leading-zero / leading-plus duplicates.
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "z.unknown",
            "loc.watch:10000",
            "time.tick:100",
            "a.unknown",
            "loc.watch:+05000",
            "time.tick:+009",
            "players",
            "loc.watch",
            "time.tick:0009"
        ]
    }"#;
    let parsed = parse_wants(doc).map_err(|err| format!("valid doc failed: {err:#}"))?;
    let ordered: Vec<Subscription> = parsed.subscribe.iter().cloned().collect();
    let expected = vec![
        Subscription::Players,
        Subscription::Tick(9),
        Subscription::Tick(100),
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS),
        Subscription::LocWatch(10_000),
        Subscription::Unknown("a.unknown".to_owned()),
        Subscription::Unknown("z.unknown".to_owned()),
    ];
    check_eq(&ordered, &expected, "canonical Subscription BTreeSet order")?;

    let specs: Vec<String> = ordered.iter().map(Subscription::spec).collect();
    let expected_specs = vec![
        "players".to_owned(),
        "time.tick:9".to_owned(),
        "time.tick:100".to_owned(),
        "loc.watch:5000".to_owned(),
        "loc.watch:10000".to_owned(),
        "a.unknown".to_owned(),
        "z.unknown".to_owned(),
    ];
    check_eq(&specs, &expected_specs, "canonical Subscription::spec() order")?;

    Ok(())
}

#[test]
fn section_1_request_args_limit_measures_compact_reserialized_json_bytes() -> Result<(), String> {
    // Raw input slice for `args` exceeds MAX_ARGS_BYTES via whitespace padding,
    // while compact `serde_json::to_vec(&args)` is only `{"k":"v"}` (9 bytes).
    let padding = " ".repeat(MAX_ARGS_BYTES + 128);
    let whitespace_padded_doc =
        format!(r#"{{"v":1,"requests":[{{"id":"r1","cap":"chat.say","args":{{{padding}"k":"v"}}}}]}}"#);
    let parsed = parse_wants(&whitespace_padded_doc)
        .map_err(|err| format!("whitespace-padded args within compact bound failed: {err:#}"))?;
    check_eq(&parsed.requests.len(), &1, "parsed request count")?;

    // Exact compact MAX_ARGS_BYTES (`{"a":"xxx..."}` = 8 + (MAX_ARGS_BYTES - 8)) passes.
    let exact_val = "x".repeat(MAX_ARGS_BYTES - 8);
    let exact_doc =
        format!(r#"{{"v":1,"requests":[{{"id":"r1","cap":"chat.say","args":{{"a":"{exact_val}"}}}}]}}"#);
    let parsed_exact = parse_wants(&exact_doc)
        .map_err(|err| format!("exact MAX_ARGS_BYTES compact args failed: {err:#}"))?;
    let req = parsed_exact
        .requests
        .first()
        .ok_or_else(|| "expected one parsed request".to_owned())?;
    let compact_len = serde_json::to_vec(&req.args)
        .map_err(|err| format!("serialize args: {err}"))?
        .len();
    check_eq(&compact_len, &MAX_ARGS_BYTES, "exact compact args length")?;

    // Compact MAX_ARGS_BYTES + 1 fails with exact diagnostic.
    let over_val = "x".repeat(MAX_ARGS_BYTES - 7);
    let over_doc =
        format!(r#"{{"v":1,"requests":[{{"id":"r1","cap":"chat.say","args":{{"a":"{over_val}"}}}}]}}"#);
    expect_err_contains(
        &over_doc,
        &format!("request args exceed {MAX_ARGS_BYTES} bytes"),
        "compact MAX_ARGS_BYTES + 1 rejection",
    )?;

    Ok(())
}

#[test]
fn section_1_u64_max_overflow_whitespace_specs_and_wants_caps_unknown_literals()
-> Result<(), String> {
    // u64::MAX parses cleanly for both time.tick and loc.watch.
    check_eq(
        &Subscription::parse("time.tick:18446744073709551615"),
        &Subscription::Tick(u64::MAX),
        "time.tick u64::MAX",
    )?;
    check_eq(
        &Subscription::parse("loc.watch:18446744073709551615"),
        &Subscription::LocWatch(u64::MAX),
        "loc.watch u64::MAX",
    )?;

    // u64::MAX + 1 overflow, whitespace-padded intervals, and sub-floor loc.watch
    // all parse as Unknown without consuming tick/loc.watch budgets.
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:1", "time.tick:2", "time.tick:3", "time.tick:18446744073709551615",
            "time.tick:18446744073709551616",
            "time.tick: 500",
            "time.tick:0",
            "loc.watch:5000", "loc.watch:6000", "loc.watch:7000", "loc.watch:18446744073709551615",
            "loc.watch:18446744073709551616",
            "loc.watch:4999",
            "loc.watch: 5000"
        ],
        "requests": [
            {"id": "r1", "cap": "time.now"}
        ]
    }"#;
    let parsed = parse_wants(doc)
        .map_err(|err| format!("u64::MAX + unknown overflow specs doc failed: {err:#}"))?;

    let expected_caps = BTreeSet::from([
        "time.tick".to_owned(),
        "loc.watch".to_owned(),
        "time.now".to_owned(),
        "time.tick:18446744073709551616".to_owned(),
        "time.tick: 500".to_owned(),
        "time.tick:0".to_owned(),
        "loc.watch:18446744073709551616".to_owned(),
        "loc.watch:4999".to_owned(),
        "loc.watch: 5000".to_owned(),
    ]);
    check_eq(
        &parsed.caps(),
        &expected_caps,
        "Wants::caps() preserves literal Unknown specs while collapsing valid intervals",
    )?;

    Ok(())
}
