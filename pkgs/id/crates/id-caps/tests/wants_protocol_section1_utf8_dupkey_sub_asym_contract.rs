//! Contract tests pinning `WANTS_PROTOCOL.md` §1 (`parse_wants`) behaviors:
//! - Duplicate-key rejection inside ignored top-level/per-request fields and
//!   nested arrays (`parse_json_without_duplicate_keys`), plus UTF-8 BOM
//!   rejection.
//! - `Subscription::parse` asymmetry between bare `"loc.watch"` vs bare
//!   `"time.tick"`, case sensitivity, whitespace, overflow, and budget
//!   isolation of `Subscription::Unknown`.
//! - UTF-8 byte-length `MAX_NAME_BYTES` enforcement and C0/DEL/C1 control
//!   character asymmetry across `request.id`, `request.cap`, and `subscribe`.
//!
//! (`Refs #2341`, `Refs #6520`, `Refs #7621`, `Refs #7929`, `Refs #10930`).

use std::collections::BTreeSet;

use anyhow::{Result, bail, ensure};
use id_caps::world_caps::{
    MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    parse_wants,
};
use serde_json::json;

fn expect_parse_err_contains(doc: &str, expected_substrings: &[&str]) -> Result<()> {
    match parse_wants(doc) {
        Ok(parsed) => bail!("expected parse_wants error for {doc:?}, got {parsed:?}"),
        Err(err) => {
            let rendered = format!("{err:#}");
            for needle in expected_substrings {
                ensure!(
                    rendered.contains(needle),
                    "expected error {rendered:?} to contain {needle:?} for doc {doc:?}"
                );
            }
            Ok(())
        }
    }
}

#[test]
fn duplicate_keys_in_ignored_fields_nested_arrays_and_utf8_bom_are_rejected() -> Result<()> {
    // Unknown top-level and per-request keys are silently ignored when valid,
    // but duplicate keys INSIDE ignored objects or nested arrays inside `args`
    // must still fail at parse time because `parse_json_without_duplicate_keys`
    // runs before field extraction.
    let valid_with_ignored = r#"{
        "v": 1,
        "ignored_top": {"a": 1, "b": 2},
        "requests": [{
            "id": "r1",
            "cap": "time.now",
            "extra_req": {"nested": [1, 2]},
            "args": {"items": [{"x": 1}, {"x": 2}]}
        }]
    }"#;
    let parsed = parse_wants(valid_with_ignored)?;
    ensure!(parsed.requests.len() == 1);

    let dup_cases: [(&str, &str); 4] = [
        (r#"{"ignored_top":{"k":1,"k":2}}"#, "k"),
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","extra_req":{"k":1,"k":2}}]}"#,
            "k",
        ),
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","args":{"items":[{"x":1,"x":2}]}}]}"#,
            "x",
        ),
        (r#"{"v":1,"v":1}"#, "v"),
    ];
    for (doc, dup_key) in dup_cases {
        expect_parse_err_contains(
            doc,
            &["wants is not JSON", "duplicate JSON object key", dup_key],
        )?;
    }

    // UTF-8 BOM prefix is rejected as invalid JSON.
    expect_parse_err_contains("\u{feff}{}", &["wants is not JSON"])?;

    Ok(())
}

#[test]
fn subscription_parse_asymmetry_whitespace_case_and_budget_isolation() -> Result<()> {
    // Bare "loc.watch" canonicalizes to `LocWatch(MIN_LOC_WATCH_INTERVAL_MS)`,
    // whereas bare "time.tick" (without `:<ms>`) parses as `Unknown("time.tick")`.
    let bare_loc = Subscription::parse("loc.watch");
    ensure!(bare_loc == Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS));
    ensure!(bare_loc.cap() == "loc.watch");
    ensure!(bare_loc.spec() == format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}"));

    let bare_tick = Subscription::parse("time.tick");
    ensure!(bare_tick == Subscription::Unknown(String::from("time.tick")));
    ensure!(bare_tick.cap() == "time.tick");
    ensure!(bare_tick.spec() == "time.tick");

    // Case sensitivity, whitespace, negative numbers, empty suffixes, and u64
    // overflow all fall back to `Subscription::Unknown(spec)` verbatim.
    let unknown_specs = [
        "Players",
        " players",
        "players ",
        "TIME.TICK:1000",
        "time.tick:",
        "time.tick:0",
        "time.tick:-1",
        "time.tick: 1000",
        "time.tick:1000 ",
        "time.tick:18446744073709551616",
        "LOC.WATCH",
        "loc.watch:",
        "loc.watch:0",
        "loc.watch:4999",
        "loc.watch:-5000",
        "loc.watch: 5000",
        "loc.watch:5000 ",
        "loc.watch.extra",
    ];
    for spec in unknown_specs {
        let sub = Subscription::parse(spec);
        ensure!(
            sub == Subscription::Unknown(spec.to_owned()),
            "expected Unknown({spec:?}), got {sub:?}"
        );
        ensure!(sub.cap() == spec);
        ensure!(sub.spec() == spec);
    }

    // Full valid budgets (`MAX_TICK_INTERVALS` + `MAX_LOC_WATCHES`) combined
    // with canonicalized duplicates AND many `Unknown` specs all parse cleanly
    // because unknowns do not consume tick or loc.watch slots.
    let mut specs: Vec<String> = Vec::new();
    for i in 1..=MAX_TICK_INTERVALS {
        specs.push(format!("time.tick:{i}"));
        specs.push(format!("time.tick:+00{i}"));
    }
    specs.push(String::from("loc.watch"));
    specs.push(format!("loc.watch:+00{MIN_LOC_WATCH_INTERVAL_MS}"));
    for i in 1..MAX_LOC_WATCHES {
        let ms = MIN_LOC_WATCH_INTERVAL_MS + (u64::try_from(i)? * 1_000);
        specs.push(format!("loc.watch:{ms}"));
    }
    for spec in unknown_specs {
        specs.push(spec.to_owned());
    }

    let doc = serde_json::to_string(&json!({ "v": 1, "subscribe": specs }))?;
    let wants = parse_wants(&doc)?;

    let tick_count = wants
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::Tick(_)))
        .count();
    let loc_count = wants
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::LocWatch(_)))
        .count();
    ensure!(tick_count == MAX_TICK_INTERVALS);
    ensure!(loc_count == MAX_LOC_WATCHES);

    Ok(())
}

#[test]
fn utf8_name_byte_bounds_control_char_asymmetry_and_caps_dedup() -> Result<()> {
    // 2-byte UTF-8 character 'é': 32 repetitions == 64 bytes (MAX_NAME_BYTES);
    // 33 repetitions == 66 bytes (exceeds MAX_NAME_BYTES despite 33 chars < 64).
    let exact_utf8 = "é".repeat(MAX_NAME_BYTES / 2);
    let over_utf8 = "é".repeat((MAX_NAME_BYTES / 2) + 1);
    ensure!(exact_utf8.len() == MAX_NAME_BYTES);
    ensure!(over_utf8.len() == MAX_NAME_BYTES + 2);

    // Exact 64-byte UTF-8 printable strings succeed in subscribe, id, and cap.
    let ok_doc = serde_json::to_string(&json!({
        "subscribe": [exact_utf8],
        "requests": [
            { "id": exact_utf8, "cap": exact_utf8, "args": null },
            { "id": "r-second", "cap": exact_utf8 }
        ]
    }))?;
    let wants = parse_wants(&ok_doc)?;
    ensure!(wants.requests.len() == 2);
    // Input order is preserved on `requests`, while `wants.caps()` deduplicates.
    let ids: Vec<&str> = wants.requests.iter().map(|req| req.id.as_str()).collect();
    ensure!(ids == vec![exact_utf8.as_str(), "r-second"]);
    ensure!(wants.caps() == BTreeSet::from([exact_utf8]));

    // 66-byte UTF-8 strings are rejected in subscribe, id, and cap respectively.
    let over_sub = serde_json::to_string(&json!({ "subscribe": [over_utf8] }))?;
    expect_parse_err_contains(
        &over_sub,
        &[&format!(
            "subscription spec must be 1 to {MAX_NAME_BYTES} bytes"
        )],
    )?;

    let over_id = serde_json::to_string(&json!({
        "requests": [{ "id": over_utf8, "cap": "time.now" }]
    }))?;
    expect_parse_err_contains(
        &over_id,
        &[&format!(
            "request id must be 1 to {MAX_NAME_BYTES} bytes without control characters"
        )],
    )?;

    let over_cap = serde_json::to_string(&json!({
        "requests": [{ "id": "r1", "cap": over_utf8 }]
    }))?;
    expect_parse_err_contains(
        &over_cap,
        &[&format!("request cap must be 1 to {MAX_NAME_BYTES} bytes")],
    )?;

    // Control characters (C0, DEL 0x7f, and Unicode C1 U+0085) are rejected in
    // `request.id`, but accepted at parse time in `request.cap` and `subscribe`.
    for ctrl in ["a\tb", "a\x7fb", "a\u{0085}b"] {
        let bad_id = serde_json::to_string(&json!({
            "requests": [{ "id": ctrl, "cap": "time.now" }]
        }))?;
        expect_parse_err_contains(
            &bad_id,
            &[&format!(
                "request id must be 1 to {MAX_NAME_BYTES} bytes without control characters"
            )],
        )?;

        let allowed_cap_and_sub = serde_json::to_string(&json!({
            "subscribe": [ctrl],
            "requests": [{ "id": "clean-id", "cap": ctrl }]
        }))?;
        let parsed = parse_wants(&allowed_cap_and_sub)?;
        ensure!(
            parsed
                .subscribe
                .contains(&Subscription::Unknown(ctrl.to_owned()))
        );
        ensure!(parsed.caps().contains(ctrl));
    }

    Ok(())
}
