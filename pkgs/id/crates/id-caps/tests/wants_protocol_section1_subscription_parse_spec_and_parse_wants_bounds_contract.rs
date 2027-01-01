//! Contract tests pinning `WANTS_PROTOCOL.md` Section 1 (lines 14-85):
//! `Subscription::parse`, `Subscription::spec`, `Subscription::cap`,
//! `Wants::caps`, duplicate JSON key rejection, `v` version validation,
//! `args` type & compact-byte bounds, control-character asymmetry, and
//! `MAX_TICK_INTERVALS` / `MAX_LOC_WATCHES` post-dedup enforcement.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants,
};

#[test]
fn subscription_parse_canonical_spec_and_cap_match_section1() {
    let players = Subscription::parse("players");
    assert_eq!(players, Subscription::Players);
    assert_eq!(players.cap(), "players");
    assert_eq!(players.spec(), "players");

    for raw in ["time.tick:500", "time.tick:00500", "time.tick:+500"] {
        let sub = Subscription::parse(raw);
        assert_eq!(sub, Subscription::Tick(500));
        assert_eq!(sub.cap(), "time.tick");
        assert_eq!(sub.spec(), "time.tick:500");
    }
    for bad_tick in ["time.tick:0", "time.tick:-1", "time.tick:abc", "time.tick:"] {
        let sub = Subscription::parse(bad_tick);
        assert_eq!(sub, Subscription::Unknown(String::from(bad_tick)));
        assert_eq!(sub.cap(), bad_tick);
        assert_eq!(sub.spec(), bad_tick);
    }

    for raw in [
        "loc.watch",
        "loc.watch:5000",
        "loc.watch:05000",
        "loc.watch:+5000",
    ] {
        let sub = Subscription::parse(raw);
        assert_eq!(sub, Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS));
        assert_eq!(sub.cap(), "loc.watch");
        assert_eq!(sub.spec(), format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}"));
    }
    for bad_loc in [
        "loc.watch:4999",
        "loc.watch:0",
        "loc.watch:fast",
        "loc.watch.extra",
    ] {
        let sub = Subscription::parse(bad_loc);
        assert_eq!(sub, Subscription::Unknown(String::from(bad_loc)));
        assert_eq!(sub.cap(), bad_loc);
        assert_eq!(sub.spec(), bad_loc);
    }
}

#[test]
fn parse_wants_rejects_oversize_duplicate_keys_and_bad_version() {
    // Document size checked before JSON parsing.
    let too_big = format!("{{\"v\":1,\"pad\":\"{}\"}}", "a".repeat(MAX_WANTS_BYTES));
    assert!(too_big.len() > MAX_WANTS_BYTES);
    assert!(parse_wants(&too_big).is_err());

    // Duplicate keys anywhere in the document are rejected.
    assert!(parse_wants(r#"{"v":1,"v":1}"#).is_err());
    assert!(parse_wants(r#"{"subscribe":[],"subscribe":[]}"#).is_err());
    assert!(
        parse_wants(r#"{"requests":[{"id":"r0","cap":"kv.get","args":{"k":"a","k":"b"}}]}"#)
            .is_err()
    );

    // Top-level must be an object; unknown top-level/request keys are ignored.
    assert!(parse_wants("[]").is_err());
    let with_unknowns = parse_wants(
        r#"{"v":1,"extra_top":true,"requests":[{"id":"r0","cap":"time.now","extra_req":42}]}"#,
    );
    assert!(with_unknowns.is_ok());

    // Optional `v` must be unsigned integer 1 (reject null, float 1.0, 2, "1").
    assert!(parse_wants("{}").is_ok());
    assert!(parse_wants(r#"{"v":1}"#).is_ok());
    assert!(parse_wants(r#"{"v":null}"#).is_err());
    assert!(parse_wants(r#"{"v":1.0}"#).is_err());
    assert!(parse_wants(r#"{"v":2}"#).is_err());
    assert!(parse_wants(r#"{"v":"1"}"#).is_err());
}

#[test]
fn parse_wants_enforces_subscribe_dedup_and_interval_limits() {
    // `subscribe` must be an array, not null.
    assert!(parse_wants(r#"{"subscribe":null}"#).is_err());

    // Raw array length > MAX_WANTS_ENTRIES rejected even if all entries deduplicate.
    let mut raw_dups = Vec::with_capacity(MAX_WANTS_ENTRIES + 1);
    for _ in 0..=MAX_WANTS_ENTRIES {
        raw_dups.push("\"players\"");
    }
    let over_raw = format!("{{\"subscribe\":[{}]}}", raw_dups.join(","));
    assert!(parse_wants(&over_raw).is_err());

    // Deduplication happens BEFORE MAX_TICK_INTERVALS and MAX_LOC_WATCHES checks.
    let dedup_ok = parse_wants(
        r#"{"subscribe":["time.tick:100","time.tick:0100","time.tick:+100","time.tick:200","time.tick:300","time.tick:400","loc.watch","loc.watch:5000","loc.watch:+5000","loc.watch:6000","loc.watch:7000","loc.watch:8000"]}"#,
    );
    assert!(dedup_ok.is_ok());
    if let Ok(wants) = dedup_ok {
        assert_eq!(
            wants
                .subscribe
                .iter()
                .filter(|s| matches!(s, Subscription::Tick(_)))
                .count(),
            MAX_TICK_INTERVALS
        );
        assert_eq!(
            wants
                .subscribe
                .iter()
                .filter(|s| matches!(s, Subscription::LocWatch(_)))
                .count(),
            MAX_LOC_WATCHES
        );
        let caps = wants.caps();
        assert!(caps.contains("time.tick"));
        assert!(caps.contains("loc.watch"));
    }

    // Exceeding MAX_TICK_INTERVALS or MAX_LOC_WATCHES after dedup fails parse_wants.
    let mut too_many_ticks = Vec::with_capacity(MAX_TICK_INTERVALS + 1);
    for i in 1..=(MAX_TICK_INTERVALS + 1) {
        too_many_ticks.push(format!("\"time.tick:{i}\""));
    }
    assert!(parse_wants(&format!("{{\"subscribe\":[{}]}}", too_many_ticks.join(","))).is_err());

    let mut too_many_locs = Vec::with_capacity(MAX_LOC_WATCHES + 1);
    for i in 0..=MAX_LOC_WATCHES {
        let ms = MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1000;
        too_many_locs.push(format!("\"loc.watch:{ms}\""));
    }
    assert!(parse_wants(&format!("{{\"subscribe\":[{}]}}", too_many_locs.join(","))).is_err());
}

#[test]
fn parse_wants_enforces_request_id_cap_args_and_order() {
    // `requests` must be an array, not null.
    assert!(parse_wants(r#"{"requests":null}"#).is_err());

    // Duplicate request ids rejected; control characters in id rejected, but allowed in cap/spec.
    assert!(
        parse_wants(
            r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"time.now"}]}"#
        )
        .is_err()
    );
    assert!(parse_wants(r#"{"requests":[{"id":"bad\nid","cap":"time.now"}]}"#).is_err());
    assert!(
        parse_wants(
            r#"{"subscribe":["spec\twith\ttab"],"requests":[{"id":"r0","cap":"cap\tname"}]}"#
        )
        .is_ok()
    );

    // Name length bounds (1..=MAX_NAME_BYTES).
    let max_name = "k".repeat(MAX_NAME_BYTES);
    let over_name = "k".repeat(MAX_NAME_BYTES + 1);
    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"{max_name}","cap":"{max_name}"}}]}}"#
        ))
        .is_ok()
    );
    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"{over_name}","cap":"time.now"}}]}}"#
        ))
        .is_err()
    );
    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"r0","cap":"{over_name}"}}]}}"#
        ))
        .is_err()
    );

    // `args` must be object or null (or omitted -> null); non-objects rejected.
    for bad_args in ["1", "\"str\"", "[]", "true"] {
        assert!(
            parse_wants(&format!(
                r#"{{"requests":[{{"id":"r0","cap":"kv.get","args":{bad_args}}}]}}"#
            ))
            .is_err()
        );
    }

    // Compact re-serialized `args` bound (MAX_ARGS_BYTES) ignores raw input whitespace.
    let padded_args = format!(
        r#"{{"requests":[{{"id":"r0","cap":"kv.get","args":{{{}"k":"v"}}}}]}}"#,
        " ".repeat(MAX_ARGS_BYTES)
    );
    assert!(parse_wants(&padded_args).is_ok());

    let over_args = format!(
        r#"{{"requests":[{{"id":"r0","cap":"kv.get","args":{{"k":"{}"}}}}]}}"#,
        "a".repeat(MAX_ARGS_BYTES)
    );
    assert!(parse_wants(&over_args).is_err());

    // Request order is preserved and omitted args defaults to null.
    let ordered = parse_wants(
        r#"{"requests":[{"id":"b","cap":"time.now"},{"id":"a","cap":"kv.get","args":null}]}"#,
    );
    assert!(ordered.is_ok());
    if let Ok(wants) = ordered {
        assert_eq!(wants.requests.len(), 2);
        assert_eq!(wants.requests[0].id, "b");
        assert!(wants.requests[0].args.is_null());
        assert_eq!(wants.requests[1].id, "a");
        assert!(wants.requests[1].args.is_null());
    }
}
