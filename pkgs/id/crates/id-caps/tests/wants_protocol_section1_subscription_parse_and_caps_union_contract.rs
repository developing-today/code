//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema` — `Subscription::parse`,
//! `cap()`, `spec()`, `Wants::caps()`, and `v` version validation):
//! - `players`, `time.tick:<ms>` (`ms > 0`), and `loc.watch:<ms>` parse into typed variants
//!   while `time.tick:0` and unrecognized specs parse into `Subscription::Unknown`
//! - `Wants::caps()` returns the deduplicated union of subscription and request capabilities
//! - `parse_wants` rejects non-1 `v` values, non-object roots, and empty subscription specs
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{Subscription, parse_wants};

#[test]
fn subscription_parse_caps_union_and_version_rules_match_section_1() {
    assert_eq!(Subscription::parse("players"), Subscription::Players);
    assert_eq!(Subscription::Players.cap(), "players");
    assert_eq!(Subscription::Players.spec(), "players");

    let tick = Subscription::parse("time.tick:250");
    assert_eq!(tick, Subscription::Tick(250));
    assert_eq!(tick.cap(), "time.tick");
    assert_eq!(tick.spec(), "time.tick:250");

    assert_eq!(
        Subscription::parse("time.tick:0"),
        Subscription::Unknown("time.tick:0".to_owned())
    );

    let watch = Subscription::parse("loc.watch:5000");
    assert_eq!(watch, Subscription::LocWatch(5000));
    assert_eq!(watch.cap(), "loc.watch");
    assert_eq!(watch.spec(), "loc.watch:5000");

    assert!(parse_wants(r#"{"v":2}"#).is_err());
    assert!(parse_wants(r#"{"v":"1"}"#).is_err());
    assert!(parse_wants("[]").is_err());
    assert!(parse_wants(r#"{"subscribe":[""]}"#).is_err());

    let parsed = parse_wants(
        r#"{"v":1,"subscribe":["players","players","time.tick:100"],"requests":[{"id":"r1","cap":"time.now"}]}"#,
    );
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), 2);
        assert_eq!(
            wants.caps(),
            BTreeSet::from([
                "players".to_owned(),
                "time.now".to_owned(),
                "time.tick".to_owned(),
            ])
        );
    }
}
