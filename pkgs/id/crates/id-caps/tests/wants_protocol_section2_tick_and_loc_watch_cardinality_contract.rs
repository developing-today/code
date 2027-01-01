//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `MAX_TICK_INTERVALS`,
//! `MAX_LOC_WATCHES`, and `MIN_LOC_WATCH_INTERVAL_MS`):
//! - `MAX_TICK_INTERVALS` (`4`): 4 distinct `time.tick:<ms>` intervals are accepted; 5 are rejected
//! - `MAX_LOC_WATCHES` (`4`): 4 distinct `loc.watch:<ms>` watches are accepted; 5 are rejected
//! - The two subscription caps are independent: 4 `time.tick:*` and 4 `loc.watch:*` in the same
//!   `subscribe` array are accepted together
//! - `MIN_LOC_WATCH_INTERVAL_MS` equals `5_000`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, parse_wants,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn tick_and_loc_watch_caps_allow_four_each_and_reject_five() -> TestResult {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let combined = serde_json::json!({
        "v": 1,
        "subscribe": [
            "time.tick:100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "loc.watch:5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
        ]
    });
    let parsed = parse_wants(&combined.to_string())?;
    assert_eq!(parsed.subscribe.len(), MAX_TICK_INTERVALS + MAX_LOC_WATCHES);

    let five_ticks = serde_json::json!({
        "subscribe": [
            "time.tick:100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:500",
        ]
    });
    assert!(parse_wants(&five_ticks.to_string()).is_err());

    let five_watches = serde_json::json!({
        "subscribe": [
            "loc.watch:5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:9000",
        ]
    });
    assert!(parse_wants(&five_watches.to_string()).is_err());
    Ok(())
}
