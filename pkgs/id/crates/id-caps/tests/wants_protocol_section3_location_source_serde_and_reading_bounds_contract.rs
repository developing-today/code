//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`LocationSource`,
//! `LocationReading`, `loc_watch_reading_event`, and `loc_watch_revocation_event`),
//! pinning snake_case wire strings, validation boundaries, exact JSON keys, and
//! consent-revocation event payload shape.

use anyhow::Result;
use id_caps::world_caps::{
    LocationReading, LocationSource, loc_watch_reading_event, loc_watch_revocation_event,
};
use serde_json::Value;

#[test]
fn location_source_wire_names_parse_and_serde_round_trip() -> Result<()> {
    let cases = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire) in cases {
        assert_eq!(source.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(source));
        let encoded = serde_json::to_string(&source)?;
        assert_eq!(encoded, format!("\"{wire}\""));
        let decoded: LocationSource = serde_json::from_str(&encoded)?;
        assert_eq!(decoded, source);
    }
    assert_eq!(LocationSource::parse("gps"), None);
    assert_eq!(LocationSource::parse("GNSS"), None);
    assert_eq!(LocationSource::parse(""), None);
    Ok(())
}

#[test]
fn location_reading_validate_enforces_finite_degree_and_accuracy_bounds() {
    let base = LocationReading {
        lat: 0.0,
        lon: 0.0,
        accuracy_m: 0.0,
        fix_age_ms: 0,
        source: LocationSource::Gnss,
    };
    assert!(base.validate().is_ok());

    let extremes = LocationReading {
        lat: 90.0,
        lon: -180.0,
        accuracy_m: 12.5,
        fix_age_ms: 1_500,
        source: LocationSource::Network,
    };
    assert!(extremes.validate().is_ok());

    let south_east = LocationReading {
        lat: -90.0,
        lon: 180.0,
        accuracy_m: 5_000.0,
        fix_age_ms: 60_000,
        source: LocationSource::Ip,
    };
    assert!(south_east.validate().is_ok());

    for bad_lat in [-90.01, 90.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let reading = LocationReading {
            lat: bad_lat,
            ..base
        };
        assert!(
            reading.validate().is_err(),
            "expected invalid lat {bad_lat}"
        );
    }
    for bad_lon in [-180.01, 180.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let reading = LocationReading {
            lon: bad_lon,
            ..base
        };
        assert!(
            reading.validate().is_err(),
            "expected invalid lon {bad_lon}"
        );
    }
    for bad_acc in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let reading = LocationReading {
            accuracy_m: bad_acc,
            ..base
        };
        assert!(
            reading.validate().is_err(),
            "expected invalid accuracy_m {bad_acc}"
        );
    }
}

#[test]
fn location_reading_to_json_and_loc_watch_reading_event_carry_exact_keys() -> Result<()> {
    let reading = LocationReading {
        lat: 44.5758,
        lon: -91.2249,
        accuracy_m: 15.0,
        fix_age_ms: 250,
        source: LocationSource::CallerSupplied,
    };
    let raw = reading.to_json();
    let raw_obj = raw.as_object();
    assert!(raw_obj.is_some());
    if let Some(obj) = raw_obj {
        assert_eq!(obj.len(), 5);
        assert!(obj.contains_key("lat"));
        assert!(obj.contains_key("lon"));
        assert!(obj.contains_key("accuracy_m"));
        assert!(obj.contains_key("fix_age_ms"));
        assert!(obj.contains_key("source"));
        assert_eq!(
            obj.get("source").and_then(Value::as_str),
            Some("caller_supplied")
        );
        assert_eq!(obj.get("fix_age_ms").and_then(Value::as_u64), Some(250));
    }

    let event_str = loc_watch_reading_event(&reading);
    let event: Value = serde_json::from_str(&event_str)?;
    let event_obj = event.as_object();
    assert!(event_obj.is_some());
    if let Some(obj) = event_obj {
        assert_eq!(obj.len(), 6);
        assert_eq!(obj.get("cap").and_then(Value::as_str), Some("loc.watch"));
        assert_eq!(
            obj.get("source").and_then(Value::as_str),
            Some("caller_supplied")
        );
        assert_eq!(obj.get("fix_age_ms").and_then(Value::as_u64), Some(250));
    }
    Ok(())
}

#[test]
fn loc_watch_revocation_event_matches_section3_exact_wire_shape() -> Result<()> {
    let event_str = loc_watch_revocation_event();
    let event: Value = serde_json::from_str(&event_str)?;
    let event_obj = event.as_object();
    assert!(event_obj.is_some());
    if let Some(obj) = event_obj {
        assert_eq!(obj.len(), 3);
        assert_eq!(obj.get("cap").and_then(Value::as_str), Some("loc.watch"));
        assert_eq!(obj.get("event").and_then(Value::as_str), Some("revoked"));
        assert_eq!(
            obj.get("reason").and_then(Value::as_str),
            Some("consent_withdrawn")
        );
    }
    Ok(())
}
