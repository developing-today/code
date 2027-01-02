//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema` — `Subscription::parse`,
//! `Subscription::cap()`, `Subscription::spec()`, `Wants::caps()`, and `v` version rules):
//! - `"players"`, `"time.tick:<ms>"`, `"loc.watch"`, `"loc.watch:<ms>"`, and unknown specs
//!   parse, canonicalize, and map to their documented capability names
//! - Zero/non-numeric `time.tick:*` and sub-floor `loc.watch:*` fall back to `Unknown(spec)`
//! - `Wants::caps()` unions subscription and request capability names
//! - `v` must be unsigned integer `1` (`null` and `1.0` are rejected)
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants};

#[test]
fn subscription_parse_spec_and_cap_match_section_1() {
    let players = Subscription::parse("players");
    assert_eq!(players, Subscription::Players);
    assert_eq!(players.cap(), "players");
    assert_eq!(players.spec(), "players");

    let tick = Subscription::parse("time.tick:+00500");
    assert_eq!(tick, Subscription::Tick(500));
    assert_eq!(tick.cap(), "time.tick");
    assert_eq!(tick.spec(), "time.tick:500");

    let loc_default = Subscription::parse("loc.watch");
    assert_eq!(
        loc_default,
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(loc_default.cap(), "loc.watch");
    assert_eq!(
        loc_default.spec(),
        format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}")
    );

    for fallback in [
        "time.tick:0",
        "time.tick:abc",
        "loc.watch:1000",
        "custom.ev",
    ] {
        let sub = Subscription::parse(fallback);
        assert_eq!(sub, Subscription::Unknown(fallback.to_owned()));
        assert_eq!(sub.cap(), fallback);
        assert_eq!(sub.spec(), fallback);
    }
}

#[test]
fn parse_wants_version_strictness_and_caps_union_match_section_1() {
    assert!(parse_wants(r#"{"v":null}"#).is_err());
    assert!(parse_wants(r#"{"v":1.0}"#).is_err());
    assert!(parse_wants(r#"{"v":2}"#).is_err());

    let parsed = parse_wants(
        r#"{"v":1,"subscribe":["time.tick:1000","loc.watch","players"],"requests":[{"id":"r0","cap":"chat.say","args":{"text":"hi"}}]}"#,
    );
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(
            wants.caps(),
            BTreeSet::from([
                "chat.say".to_owned(),
                "loc.watch".to_owned(),
                "players".to_owned(),
                "time.tick".to_owned(),
            ])
        );
    }
}
