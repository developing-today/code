//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (lines 14-85):
//! `parse_wants` schema rules, `Subscription::parse`/`cap`/`spec`,
//! `Request` validation, and `Wants::caps()` union semantics.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, WANTS_VERSION, Wants, parse_wants,
};

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn section1_version_validation_and_unknown_key_tolerance() {
    assert_eq!(WANTS_VERSION, 1);

    let minimal = parse_wants("{}");
    assert!(minimal.is_ok());
    if let Ok(wants) = minimal {
        assert_eq!(wants, Wants::default());
    }

    let with_unknown_keys = parse_wants(
        r#"{"v":1,"extra_top":true,"requests":[{"id":"r0","cap":"time.now","extra_req":123}]}"#,
    );
    assert!(with_unknown_keys.is_ok());
    if let Ok(wants) = with_unknown_keys {
        assert_eq!(wants.requests.len(), 1);
        assert_eq!(wants.requests[0].id, "r0");
        assert_eq!(wants.requests[0].cap, "time.now");
        assert!(wants.requests[0].args.is_null());
    }

    for invalid_version in [
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":1.0}"#,
        r#"{"v":null}"#,
        r#"{"v":"1"}"#,
    ] {
        assert!(parse_wants(invalid_version).is_err());
    }

    // Top-level must be a JSON object, and duplicate keys are rejected everywhere.
    assert!(parse_wants("[]").is_err());
    assert!(parse_wants("null").is_err());
    assert!(parse_wants(r#"{"v":1,"v":1}"#).is_err());
    assert!(
        parse_wants(r#"{"requests":[{"id":"r0","cap":"time.now","args":{"a":1,"a":2}}]}"#).is_err()
    );
}

#[test]
fn section1_subscription_parse_canonicalization_and_deduplication() {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let players = Subscription::parse("players");
    assert_eq!(players, Subscription::Players);
    assert_eq!(players.cap(), "players");
    assert_eq!(players.spec(), "players");

    let tick_leading_zero = Subscription::parse("time.tick:00500");
    let tick_plus = Subscription::parse("time.tick:+500");
    assert_eq!(tick_leading_zero, Subscription::Tick(500));
    assert_eq!(tick_plus, Subscription::Tick(500));
    assert_eq!(tick_leading_zero.cap(), "time.tick");
    assert_eq!(tick_leading_zero.spec(), "time.tick:500");

    assert_eq!(
        Subscription::parse("time.tick:0"),
        Subscription::Unknown("time.tick:0".to_owned())
    );
    assert_eq!(
        Subscription::parse("time.tick:abc"),
        Subscription::Unknown("time.tick:abc".to_owned())
    );

    let loc_default = Subscription::parse("loc.watch");
    let loc_canonical = Subscription::parse("loc.watch:+05000");
    assert_eq!(
        loc_default,
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        loc_canonical,
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(loc_default.cap(), "loc.watch");
    assert_eq!(loc_default.spec(), "loc.watch:5000");

    // Sub-floor or non-numeric loc.watch parses as Unknown rather than failing parse_wants.
    let sub_floor = Subscription::parse("loc.watch:4999");
    assert_eq!(
        sub_floor,
        Subscription::Unknown("loc.watch:4999".to_owned())
    );
    assert_eq!(sub_floor.cap(), "loc.watch:4999");

    let doc = parse_wants(
        r#"{"v":1,"subscribe":["time.tick:00500","time.tick:+500","loc.watch","loc.watch:5000","loc.watch:4999"]}"#,
    );
    assert!(doc.is_ok());
    if let Ok(wants) = doc {
        assert_eq!(wants.subscribe.len(), 3);
        assert!(wants.subscribe.contains(&Subscription::Tick(500)));
        assert!(wants.subscribe.contains(&Subscription::LocWatch(5_000)));
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
        );
    }
}

#[test]
fn section1_tick_and_loc_watch_distinct_limits_checked_after_deduplication() {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);

    // 5 raw tick entries that deduplicate to 4 distinct intervals succeed.
    let ok_ticks = parse_wants(
        r#"{"subscribe":["time.tick:100","time.tick:0100","time.tick:200","time.tick:300","time.tick:400"]}"#,
    );
    assert!(ok_ticks.is_ok());

    // 5 distinct tick intervals fail.
    let too_many_ticks = parse_wants(
        r#"{"subscribe":["time.tick:100","time.tick:200","time.tick:300","time.tick:400","time.tick:500"]}"#,
    );
    assert!(too_many_ticks.is_err());

    // 5 raw loc.watch entries that deduplicate to 4 distinct intervals succeed.
    let ok_locs = parse_wants(
        r#"{"subscribe":["loc.watch","loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000"]}"#,
    );
    assert!(ok_locs.is_ok());

    // 5 distinct loc.watch intervals fail.
    let too_many_locs = parse_wants(
        r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#,
    );
    assert!(too_many_locs.is_err());
}

#[test]
fn section1_requests_order_id_constraints_and_args_type_rules() {
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8 * 1024);
    assert_eq!(MAX_WANTS_BYTES, 64 * 1024);
    assert_eq!(MAX_WANTS_ENTRIES, 64);

    // Order is preserved; omitted args defaults to null; null and object are valid.
    let ordered = parse_wants(
        r#"{"requests":[{"id":"second","cap":"time.now"},{"id":"first","cap":"kv.get","args":null},{"id":"third","cap":"kv.set","args":{"k":"v"}}]}"#,
    );
    assert!(ordered.is_ok());
    if let Ok(wants) = ordered {
        let ids: Vec<&str> = wants.requests.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["second", "first", "third"]);
        assert!(wants.requests[0].args.is_null());
        assert!(wants.requests[1].args.is_null());
        assert!(wants.requests[2].args.is_object());
    }

    // Duplicate request ids and control characters in request id are rejected.
    assert!(
        parse_wants(
            r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"time.now"}]}"#
        )
        .is_err()
    );
    assert!(
        parse_wants(
            r#"{"requests":[{"id":"bad
id","cap":"time.now"}]}"#
        )
        .is_err()
    );
    assert!(parse_wants(r#"{"requests":[{"id":"","cap":"time.now"}]}"#).is_err());

    // Non-object / non-null args are rejected.
    for bad_args in [
        r#"{"requests":[{"id":"r0","cap":"time.now","args":42}]}"#,
        r#"{"requests":[{"id":"r0","cap":"time.now","args":"str"}]}"#,
        r#"{"requests":[{"id":"r0","cap":"time.now","args":[]}]}"#,
        r#"{"requests":[{"id":"r0","cap":"time.now","args":true}]}"#,
    ] {
        assert!(parse_wants(bad_args).is_err());
    }

    // subscribe and requests must be JSON arrays when present (never null).
    assert!(parse_wants(r#"{"subscribe":null}"#).is_err());
    assert!(parse_wants(r#"{"requests":null}"#).is_err());
}

#[test]
fn section1_wants_caps_unions_subscriptions_and_requests() {
    let parsed = parse_wants(
        r#"{"v":1,"subscribe":["players","time.tick:1000","loc.watch:5000","custom.sub"],"requests":[{"id":"r0","cap":"kv.get"},{"id":"r1","cap":"time.tick"}]}"#,
    );
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(
            wants.caps(),
            string_set(&["players", "time.tick", "loc.watch", "custom.sub", "kv.get"])
        );
    }
}
