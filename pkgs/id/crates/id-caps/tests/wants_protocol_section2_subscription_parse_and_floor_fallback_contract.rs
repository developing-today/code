//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `Subscription::parse` and
//! `Subscription::cap` positive-interval and `MIN_LOC_WATCH_INTERVAL_MS` floor enforcement):
//! - `"players"` parses to `Subscription::Players` (`cap() == "players"`)
//! - `"time.tick:<ms>"` parses positive integers to `Subscription::Tick(ms)` (`cap() == "time.tick"`),
//!   while zero or non-numeric intervals fall back to `Subscription::Unknown`
//! - `"loc.watch"` defaults to `Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)` (`5000`),
//!   values `>= 5000` parse to `Subscription::LocWatch(ms)` (`cap() == "loc.watch"`), and
//!   sub-floor values (`4999`, `0`) fall back to `Subscription::Unknown`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MIN_LOC_WATCH_INTERVAL_MS, Subscription};

#[test]
fn subscription_parse_enforces_positive_tick_and_loc_watch_floor() {
    let players = Subscription::parse("players");
    assert_eq!(players, Subscription::Players);
    assert_eq!(players.cap(), "players");

    let tick = Subscription::parse("time.tick:250");
    assert_eq!(tick, Subscription::Tick(250));
    assert_eq!(tick.cap(), "time.tick");

    for bad_tick in ["time.tick:0", "time.tick:", "time.tick:abc"] {
        let parsed = Subscription::parse(bad_tick);
        assert_eq!(parsed, Subscription::Unknown(bad_tick.to_owned()));
        assert_eq!(parsed.cap(), bad_tick);
    }

    let loc_default = Subscription::parse("loc.watch");
    assert_eq!(
        loc_default,
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(loc_default.cap(), "loc.watch");

    let loc_exact = Subscription::parse("loc.watch:5000");
    assert_eq!(loc_exact, Subscription::LocWatch(5_000));
    assert_eq!(loc_exact.cap(), "loc.watch");

    for bad_loc in ["loc.watch:4999", "loc.watch:0", "loc.watch:abc"] {
        let parsed = Subscription::parse(bad_loc);
        assert_eq!(parsed, Subscription::Unknown(bad_loc.to_owned()));
        assert_eq!(parsed.cap(), bad_loc);
    }
}
