//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — `Subscription`
//! parsing, canonicalization, and `BTreeSet` deduplication):
//! - `"players"`, `"time.tick:<ms>"`, `"loc.watch"`, and `"loc.watch:<ms>"` parse into their
//!   canonical `Subscription` variants, `cap()`, and `spec()` strings
//! - Leading zeros and leading `+` on `time.tick` and `loc.watch` intervals parse to the same
//!   `u64`, deduplicate in `parse_wants`, and canonicalize via `spec()`
//! - Zero/non-numeric `time.tick` and sub-floor (`< MIN_LOC_WATCH_INTERVAL_MS`) or malformed
//!   `loc.watch` specs parse as `Subscription::Unknown(spec)` with `sub.cap() == spec`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn subscription_parse_cap_and_spec_canonicalize_known_and_unknown_specs() {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5000);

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

    for raw in [
        "loc.watch",
        "loc.watch:5000",
        "loc.watch:05000",
        "loc.watch:+5000",
    ] {
        let sub = Subscription::parse(raw);
        assert_eq!(sub, Subscription::LocWatch(5000));
        assert_eq!(sub.cap(), "loc.watch");
        assert_eq!(sub.spec(), "loc.watch:5000");
    }

    for unknown in [
        "time.tick:0",
        "time.tick:abc",
        "loc.watch:4999",
        "loc.watch:0",
        "loc.watch:fast",
        "custom.topic",
    ] {
        let sub = Subscription::parse(unknown);
        assert_eq!(sub, Subscription::Unknown(unknown.to_owned()));
        assert_eq!(sub.cap(), unknown);
        assert_eq!(sub.spec(), unknown);
    }
}

#[test]
fn parse_wants_deduplicates_canonical_ticks_and_loc_watches_before_counting() -> TestResult {
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "players",
            "players",
            "time.tick:500",
            "time.tick:00500",
            "time.tick:+500",
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:+05000",
            "time.tick:0",
            "loc.watch:4999"
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert_eq!(wants.subscribe.len(), 5);
    assert!(wants.subscribe.contains(&Subscription::Players));
    assert!(wants.subscribe.contains(&Subscription::Tick(500)));
    assert!(wants.subscribe.contains(&Subscription::LocWatch(5000)));
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown("time.tick:0".to_owned()))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
    );
    Ok(())
}
