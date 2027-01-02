//! Contract tests for `WANTS_PROTOCOL.md` §2.1 (`Core Protocol Limits`):
//! - Core numeric constants (`WANTS_VERSION`, `MAX_WANTS_BYTES`, `MAX_WANTS_ENTRIES`,
//!   `MAX_NAME_BYTES`, `MAX_ARGS_BYTES`, `MAX_EVENT_BYTES`, `MAX_TICK_INTERVALS`,
//!   `MAX_LOC_WATCHES`, `MIN_LOC_WATCH_INTERVAL_MS`) match §2.1 verbatim
//! - `parse_wants` accepts up to `MAX_TICK_INTERVALS` distinct ticks and rejects `+1`,
//!   and accepts up to `MAX_LOC_WATCHES` distinct `loc.watch` intervals and rejects `+1`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_EVENT_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS,
    MAX_WANTS_BYTES, MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, WANTS_VERSION, parse_wants,
};

#[test]
fn core_protocol_limit_constants_and_subscription_caps_match_section_2_1() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 65_536);
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8_192);
    assert_eq!(MAX_EVENT_BYTES, 65_536);
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let ok_ticks =
        r#"{"subscribe":["time.tick:100","time.tick:200","time.tick:300","time.tick:400"]}"#;
    assert!(parse_wants(ok_ticks).is_ok());

    let too_many_ticks = r#"{"subscribe":["time.tick:100","time.tick:200","time.tick:300","time.tick:400","time.tick:500"]}"#;
    assert!(parse_wants(too_many_ticks).is_err());

    let ok_watches =
        r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000"]}"#;
    assert!(parse_wants(ok_watches).is_ok());

    let too_many_watches = r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    assert!(parse_wants(too_many_watches).is_err());
}
