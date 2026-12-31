//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `loc.watch` interval floor
//! and runtime limit constants):
//! - `parse_loc_watch_interval_ms` defaults bare `"loc.watch"` to `MIN_LOC_WATCH_INTERVAL_MS` (`5000`),
//!   accepts `>= 5000` ms, and rejects sub-floor / malformed specs with `"bad_args"`
//! - `MAX_EVENT_BYTES` (`65536`), `MAX_PENDING_FORMS` (`64`), `MAX_TICK_INTERVALS` (`4`),
//!   `MAX_LOC_WATCHES` (`4`), `MIN_LOC_WATCH_INTERVAL_MS` (`5000`), and `UNKNOWN_CAP_USAGE_KEY`
//!   (`"<unknown>"`) match the documented limits
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_EVENT_BYTES, MAX_LOC_WATCHES, MAX_PENDING_FORMS, MAX_TICK_INTERVALS,
    MIN_LOC_WATCH_INTERVAL_MS, UNKNOWN_CAP_USAGE_KEY, parse_loc_watch_interval_ms,
};

#[test]
fn runtime_enforced_limit_constants_match_wants_protocol_section2() {
    assert_eq!(MAX_EVENT_BYTES, 64 * 1024);
    assert_eq!(MAX_PENDING_FORMS, 64);
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
}

#[test]
fn parse_loc_watch_interval_ms_enforces_default_and_floor_boundary() {
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:60000"), Ok(60_000));

    for bad in [
        "loc.watch:4999",
        "loc.watch:0",
        "loc.watch:",
        "loc.watch:abc",
        "loc.watchx:5000",
        "tick:5000",
    ] {
        let err = parse_loc_watch_interval_ms(bad);
        assert!(err.is_err(), "expected error for {bad}");
        if let Err(cap_err) = err {
            assert_eq!(cap_err.code(), "bad_args", "wrong error code for {bad}");
        }
    }
}
