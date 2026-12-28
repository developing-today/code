//! Contract tests pinning `WANTS_PROTOCOL.md` §1 (`parse_wants`, `Subscription`,
//! `parse_loc_watch_interval_ms`, and `Wants::caps`) against `id_caps::world_caps`.
//!
//! Covers behavioral details in `world_caps.rs`:
//! - Exact advisory refusal reasons returned by `parse_loc_watch_interval_ms`.
//! - Pre-limit `BTreeSet<Subscription>` deduplication of canonicalized
//!   `time.tick:<ms>` and `loc.watch[:<ms>]` specs before `MAX_TICK_INTERVALS`
//!   and `MAX_LOC_WATCHES` checks.
//! - Invalid/sub-floor specs parsing as `Subscription::Unknown(spec)` without
//!   consuming `MAX_TICK_INTERVALS` or `MAX_LOC_WATCHES` slots.
//! - `Wants::caps()` unioning `Subscription::cap()` and `Request.cap` into a
//!   deduplicated capability set.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    parse_loc_watch_interval_ms, parse_wants,
};

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parse_loc_watch_interval_ms_enforces_floor_and_advisory_reasons() {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    // Accepted forms at or above the floor (including leading zeros and '+').
    assert_eq!(parse_loc_watch_interval_ms("loc.watch"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:05000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:+5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:15000"), Ok(15_000));

    // Foreign prefix or non-colon suffix.
    assert_eq!(
        parse_loc_watch_interval_ms("players"),
        Err(CapError::bad_args_with("not a loc.watch spec"))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch.fast"),
        Err(CapError::bad_args_with("not a loc.watch spec"))
    );

    // Non-numeric interval.
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:"),
        Err(CapError::bad_args_with(
            "loc.watch interval is not a number"
        ))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:abc"),
        Err(CapError::bad_args_with(
            "loc.watch interval is not a number"
        ))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:-5000"),
        Err(CapError::bad_args_with(
            "loc.watch interval is not a number"
        ))
    );

    // Sub-floor interval.
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:0"),
        Err(CapError::bad_args_with(
            "loc.watch interval below the floor"
        ))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:4999"),
        Err(CapError::bad_args_with(
            "loc.watch interval below the floor"
        ))
    );
}

#[test]
fn parse_wants_deduplicates_before_interval_limits_and_unknowns_do_not_consume_slots() {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);

    // 6 raw tick entries collapse to 4 distinct intervals; invalid tick:0 is Unknown (no slot used).
    let ok_ticks = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100",
            "time.tick:0100",
            "time.tick:+100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:0"
        ]
    }"#;
    let parsed_ticks = parse_wants(ok_ticks);
    assert!(parsed_ticks.is_ok());
    if let Ok(wants) = parsed_ticks {
        assert_eq!(wants.subscribe.len(), 5);
        assert!(wants.subscribe.contains(&Subscription::Tick(100)));
        assert!(wants.subscribe.contains(&Subscription::Tick(400)));
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("time.tick:0".to_owned()))
        );
    }

    // Adding a 5th distinct tick interval fails parse_wants.
    let too_many_ticks = r#"{
        "subscribe": [
            "time.tick:100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:500"
        ]
    }"#;
    assert!(parse_wants(too_many_ticks).is_err());

    // 7 raw loc.watch entries collapse to 4 distinct intervals; sub-floor 1000 is Unknown (no slot).
    let ok_watches = r#"{
        "subscribe": [
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:05000",
            "loc.watch:+5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:1000"
        ]
    }"#;
    let parsed_watches = parse_wants(ok_watches);
    assert!(parsed_watches.is_ok());
    if let Ok(wants) = parsed_watches {
        assert_eq!(wants.subscribe.len(), 5);
        assert!(wants.subscribe.contains(&Subscription::LocWatch(5_000)));
        assert!(wants.subscribe.contains(&Subscription::LocWatch(8_000)));
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch:1000".to_owned()))
        );
    }

    // Adding a 5th distinct loc.watch interval fails parse_wants.
    let too_many_watches = r#"{
        "subscribe": [
            "loc.watch",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:9000"
        ]
    }"#;
    assert!(parse_wants(too_many_watches).is_err());
}

#[test]
fn wants_caps_unions_subscriptions_and_requests_with_canonical_specs() {
    let doc = r#"{
        "v": 1,
        "subscribe": ["players", "time.tick:0500", "loc.watch", "custom.sub"],
        "requests": [
            {"id": "r1", "cap": "chat.say", "args": {"text": "hi"}},
            {"id": "r2", "cap": "players"}
        ]
    }"#;
    let parsed = parse_wants(doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(
            wants.caps(),
            string_set(&[
                "players",
                "time.tick",
                "loc.watch",
                "custom.sub",
                "chat.say"
            ])
        );
        assert_eq!(
            Subscription::parse("time.tick:0500").spec(),
            "time.tick:500"
        );
        assert_eq!(Subscription::parse("loc.watch").spec(), "loc.watch:5000");
        assert_eq!(Subscription::parse("custom.sub").cap(), "custom.sub");
    }
}
