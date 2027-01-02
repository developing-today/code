//! Contract tests for `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes` —
//! `LocationReading`, `loc_watch_reading_event`, `refuse_beyond_ceiling`, and
//! `UNKNOWN_CAP_USAGE_KEY`):
//! - `LocationReading::validate` enforces `lat ∈ [-90, 90]`, `lon ∈ [-180, 180]`,
//!   `accuracy_m >= 0.0` (all finite)
//! - `LocationReading::refuse_beyond_ceiling` allows `accuracy_m <= ceiling_m` and
//!   returns `Err(CapError::precision_ceiling())` when `accuracy_m > ceiling_m`
//! - `loc_watch_reading_event` emits `"cap": "loc.watch"` with `{lat, lon, accuracy_m,
//!   fix_age_ms, source}`
//! - `UNKNOWN_CAP_USAGE_KEY == "<unknown>"`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CapError, LocationReading, LocationSource, UNKNOWN_CAP_USAGE_KEY, loc_watch_reading_event,
};

#[test]
fn location_reading_validation_ceiling_and_wire_event_match_section_3() {
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");

    let reading = LocationReading {
        lat: 44.5819,
        lon: -91.2268,
        accuracy_m: 12.5,
        fix_age_ms: 420,
        source: LocationSource::Gnss,
    };
    assert!(reading.validate().is_ok());
    assert!(reading.refuse_beyond_ceiling(12.5).is_ok());
    assert_eq!(
        reading.refuse_beyond_ceiling(12.0),
        Err(CapError::precision_ceiling())
    );

    let bad_lat = LocationReading {
        lat: 91.0,
        ..reading
    };
    assert!(bad_lat.validate().is_err());

    let bad_accuracy = LocationReading {
        accuracy_m: -1.0,
        ..reading
    };
    assert!(bad_accuracy.validate().is_err());

    let event: serde_json::Value =
        serde_json::from_str(&loc_watch_reading_event(&reading)).unwrap_or_default();
    assert_eq!(event["cap"], "loc.watch");
    assert_eq!(event["source"], "gnss");
    assert_eq!(event["fix_age_ms"], 420);
}
