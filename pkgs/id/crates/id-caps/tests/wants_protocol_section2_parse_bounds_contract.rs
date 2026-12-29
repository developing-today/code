//! Contract tests locking `WANTS_PROTOCOL.md` Section 2.1 ("Document,
//! Subscription, and Event Framing Limits") against `id_caps::world_caps`
//! exact boundary enforcement in `parse_wants` and `parse_loc_watch_interval_ms`.
//!
//! Refs #2341, Refs #7621, Refs #7929, Refs #20792, Refs #1068.

use id_caps::world_caps::{
    CapError, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_loc_watch_interval_ms,
    parse_wants,
};
use serde_json::json;

#[test]
fn parse_loc_watch_interval_ms_enforces_floor_and_error_reasons() {
    // Bare `loc.watch` defaults to `MIN_LOC_WATCH_INTERVAL_MS` (5,000 ms).
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    // Exact floor and above are accepted.
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:5000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:60000"), Ok(60_000));

    // `u64::from_str` accepts leading `+` and leading zeroes.
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:+5000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:005000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );

    // Below floor (`0` and `MIN_LOC_WATCH_INTERVAL_MS - 1`) returns `bad_args`
    // with the exact floor advisory reason.
    for spec in ["loc.watch:0", "loc.watch:4999"] {
        assert_eq!(
            parse_loc_watch_interval_ms(spec),
            Err(CapError::bad_args_with(
                "loc.watch interval below the floor"
            ))
        );
    }

    // Non-numeric suffixes return `bad_args` with the non-number advisory reason.
    for spec in [
        "loc.watch:",
        "loc.watch:abc",
        "loc.watch:-5000",
        "loc.watch:5000ms",
    ] {
        assert_eq!(
            parse_loc_watch_interval_ms(spec),
            Err(CapError::bad_args_with(
                "loc.watch interval is not a number"
            ))
        );
    }

    // Foreign specs (or suffix without `:`) return `bad_args` with the foreign-spec reason.
    for spec in [
        "",
        "players",
        "time.tick:5000",
        "loc.watch_extra",
        "loc.watch/5000",
    ] {
        assert_eq!(
            parse_loc_watch_interval_ms(spec),
            Err(CapError::bad_args_with("not a loc.watch spec"))
        );
    }
}

#[test]
fn parse_wants_enforces_exact_max_wants_bytes_and_name_bytes_boundaries() -> Result<(), String> {
    // Exact `MAX_WANTS_BYTES` document succeeds; `MAX_WANTS_BYTES + 1` fails.
    let mut exact_doc = String::with_capacity(MAX_WANTS_BYTES);
    exact_doc.push_str("{}");
    exact_doc.push_str(&" ".repeat(MAX_WANTS_BYTES - 2));
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    let parsed = parse_wants(&exact_doc).map_err(|err| format!("exact MAX_WANTS_BYTES: {err}"))?;
    assert!(parsed.subscribe.is_empty());
    assert!(parsed.requests.is_empty());

    let mut over_doc = exact_doc;
    over_doc.push(' ');
    assert_eq!(over_doc.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over_doc).is_err());

    // Exact `MAX_NAME_BYTES` (64) succeeds for `subscribe`, `request.id`, and `request.cap`.
    let name_64 = "a".repeat(MAX_NAME_BYTES);
    let name_65 = "a".repeat(MAX_NAME_BYTES + 1);

    let ok_names = serde_json::to_string(&json!({
        "v": 1,
        "subscribe": [name_64],
        "requests": [{"id": name_64, "cap": name_64}]
    }))
    .map_err(|err| format!("serialize ok_names: {err}"))?;
    let parsed_names = parse_wants(&ok_names).map_err(|err| format!("64-byte names: {err}"))?;
    assert_eq!(parsed_names.subscribe.len(), 1);
    assert_eq!(parsed_names.requests.len(), 1);

    // 0-byte and 65-byte values fail for each of `subscribe`, `request.id`, and `request.cap`.
    let bad_docs = [
        json!({"subscribe": [""]}),
        json!({"subscribe": [name_65]}),
        json!({"requests": [{"id": "", "cap": "time.now"}]}),
        json!({"requests": [{"id": name_65, "cap": "time.now"}]}),
        json!({"requests": [{"id": "r1", "cap": ""}]}),
        json!({"requests": [{"id": "r1", "cap": name_65}]}),
    ];
    for doc in bad_docs {
        let raw = serde_json::to_string(&doc).map_err(|err| format!("serialize bad_doc: {err}"))?;
        assert!(parse_wants(&raw).is_err());
    }

    Ok(())
}

#[test]
fn parse_wants_enforces_max_wants_entries_per_array_and_pre_dedup() -> Result<(), String> {
    // 64 subscriptions AND 64 requests simultaneously in one document succeed.
    let subs_64: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|idx| format!("custom.sub.{idx}"))
        .collect();
    let reqs_64: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|idx| json!({"id": format!("r{idx}"), "cap": "time.now"}))
        .collect();

    let both_max = serde_json::to_string(&json!({
        "v": 1,
        "subscribe": subs_64,
        "requests": reqs_64
    }))
    .map_err(|err| format!("serialize both_max: {err}"))?;
    let parsed = parse_wants(&both_max).map_err(|err| format!("64+64 entries: {err}"))?;
    assert_eq!(parsed.subscribe.len(), MAX_WANTS_ENTRIES);
    assert_eq!(parsed.requests.len(), MAX_WANTS_ENTRIES);

    // 65 identical `"players"` entries still fail because `MAX_WANTS_ENTRIES` is
    // checked against raw array length before `BTreeSet` deduplication.
    let dup_subs_65 = vec!["players"; MAX_WANTS_ENTRIES + 1];
    let raw_dup_subs = serde_json::to_string(&json!({"subscribe": dup_subs_65}))
        .map_err(|err| format!("serialize dup_subs_65: {err}"))?;
    assert!(parse_wants(&raw_dup_subs).is_err());

    // 65 distinct requests fail.
    let reqs_65: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|idx| json!({"id": format!("r{idx}"), "cap": "time.now"}))
        .collect();
    let raw_reqs_65 = serde_json::to_string(&json!({"requests": reqs_65}))
        .map_err(|err| format!("serialize reqs_65: {err}"))?;
    assert!(parse_wants(&raw_reqs_65).is_err());

    Ok(())
}

#[test]
fn parse_wants_enforces_max_tick_intervals_and_max_loc_watches_post_dedup() -> Result<(), String> {
    // 4 distinct ticks + 4 distinct loc.watches (with equivalent loc.watch
    // spellings deduplicating into a single `LocWatch(5000)` slot) + invalid
    // below-floor/zero specs (which parse as `Unknown` and do not consume slots).
    let valid = serde_json::to_string(&json!({
        "subscribe": [
            "time.tick:100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:+100",
            "time.tick:0",
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:+5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:4999"
        ]
    }))
    .map_err(|err| format!("serialize valid subs: {err}"))?;

    let parsed = parse_wants(&valid).map_err(|err| format!("4 ticks + 4 loc watches: {err}"))?;
    let tick_count = parsed
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::Tick(_)))
        .count();
    let loc_count = parsed
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::LocWatch(_)))
        .count();
    assert_eq!(tick_count, MAX_TICK_INTERVALS);
    assert_eq!(loc_count, MAX_LOC_WATCHES);
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown(String::from("time.tick:0")))
    );
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown(String::from("loc.watch:4999")))
    );

    // A 5th distinct `time.tick` interval is rejected.
    let five_ticks = serde_json::to_string(&json!({
        "subscribe": [
            "time.tick:100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:500"
        ]
    }))
    .map_err(|err| format!("serialize five_ticks: {err}"))?;
    assert!(parse_wants(&five_ticks).is_err());

    // A 5th distinct `loc.watch` interval is rejected.
    let five_locs = serde_json::to_string(&json!({
        "subscribe": [
            "loc.watch",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:9000"
        ]
    }))
    .map_err(|err| format!("serialize five_locs: {err}"))?;
    assert!(parse_wants(&five_locs).is_err());

    Ok(())
}
