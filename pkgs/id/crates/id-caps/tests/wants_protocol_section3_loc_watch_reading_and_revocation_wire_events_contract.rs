//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (Response Events and Error Codes):
//! `loc_watch_reading_event` wire shape across all 4 `LocationSource` variants,
//! `loc_watch_revocation_event` exact JSON keys/values, `LocationReading::to_json` vs
//! `loc_watch_reading_event` `"cap"` injection, and `LocationReading::validate` /
//! `refuse_beyond_ceiling` boundaries.
//!
//! Refs #31813

use id_caps::world_caps::{
    CapError, LocationReading, LocationSource, loc_watch_reading_event, loc_watch_revocation_event,
};
use serde_json::Value;

fn parse_json_object(raw: &str) -> Result<serde_json::Map<String, Value>, String> {
    let parsed: Value = serde_json::from_str(raw)
        .map_err(|err| format!("expected valid JSON object, got error: {err}"))?;
    match parsed {
        Value::Object(map) => Ok(map),
        other => Err(format!("expected JSON object, got: {other}")),
    }
}

#[test]
fn loc_watch_reading_event_emits_exact_six_keys_for_all_four_sources() -> Result<(), String> {
    let sources: [(LocationSource, &str, f64, f64, f64, u64); 4] = [
        (LocationSource::Gnss, "gnss", 44.576_1, -91.225_4, 4.5, 120),
        (
            LocationSource::Network,
            "network",
            -33.868_8,
            151.209_3,
            45.0,
            850,
        ),
        (
            LocationSource::Ip,
            "ip",
            51.507_4,
            -0.127_8,
            5_000.0,
            12_000,
        ),
        (
            LocationSource::CallerSupplied,
            "caller_supplied",
            0.0,
            0.0,
            0.0,
            0,
        ),
    ];

    for (source, expected_wire, lat, lon, accuracy_m, fix_age_ms) in sources {
        assert_eq!(source.as_str(), expected_wire);
        assert_eq!(LocationSource::parse(expected_wire), Some(source));

        let reading = LocationReading {
            lat,
            lon,
            accuracy_m,
            fix_age_ms,
            source,
        };
        assert!(reading.validate().is_ok());

        let base_json = reading.to_json();
        let base_obj = base_json
            .as_object()
            .ok_or_else(|| String::from("LocationReading::to_json must return a JSON object"))?;
        assert_eq!(base_obj.len(), 5);
        assert!(base_obj.get("cap").is_none());

        let wire = loc_watch_reading_event(&reading);
        let obj = parse_json_object(&wire)?;
        assert_eq!(obj.len(), 6);
        assert_eq!(obj.get("cap").and_then(Value::as_str), Some("loc.watch"));
        assert_eq!(
            obj.get("lat").and_then(Value::as_f64).map(f64::to_bits),
            Some(lat.to_bits())
        );
        assert_eq!(
            obj.get("lon").and_then(Value::as_f64).map(f64::to_bits),
            Some(lon.to_bits())
        );
        assert_eq!(
            obj.get("accuracy_m")
                .and_then(Value::as_f64)
                .map(f64::to_bits),
            Some(accuracy_m.to_bits())
        );
        assert_eq!(
            obj.get("fix_age_ms").and_then(Value::as_u64),
            Some(fix_age_ms)
        );
        assert_eq!(
            obj.get("source").and_then(Value::as_str),
            Some(expected_wire)
        );
    }
    Ok(())
}

#[test]
fn loc_watch_revocation_event_matches_exact_protocol_wire_contract() -> Result<(), String> {
    let raw = loc_watch_revocation_event();
    let obj = parse_json_object(&raw)?;
    assert_eq!(obj.len(), 3);
    assert_eq!(obj.get("cap").and_then(Value::as_str), Some("loc.watch"));
    assert_eq!(obj.get("event").and_then(Value::as_str), Some("revoked"));
    assert_eq!(
        obj.get("reason").and_then(Value::as_str),
        Some("consent_withdrawn")
    );
    Ok(())
}

#[test]
fn location_source_parse_rejects_unknown_and_case_mismatched_names() {
    for invalid in [
        "",
        "GNSS",
        "Network",
        "IP",
        "caller-supplied",
        "callerSupplied",
        "gps",
        "wifi",
        " gnss",
        "gnss ",
    ] {
        assert_eq!(LocationSource::parse(invalid), None);
    }
}

#[test]
fn location_reading_validate_enforces_exact_coordinate_and_accuracy_bounds() {
    let valid_extremes = [
        LocationReading {
            lat: -90.0,
            lon: -180.0,
            accuracy_m: 0.0,
            fix_age_ms: 0,
            source: LocationSource::Gnss,
        },
        LocationReading {
            lat: 90.0,
            lon: 180.0,
            accuracy_m: 1_000_000.0,
            fix_age_ms: u64::MAX,
            source: LocationSource::Ip,
        },
    ];
    for reading in valid_extremes {
        assert!(reading.validate().is_ok());
    }

    let invalid_cases = [
        LocationReading {
            lat: -90.000_1,
            lon: 0.0,
            accuracy_m: 1.0,
            fix_age_ms: 0,
            source: LocationSource::Gnss,
        },
        LocationReading {
            lat: 90.000_1,
            lon: 0.0,
            accuracy_m: 1.0,
            fix_age_ms: 0,
            source: LocationSource::Gnss,
        },
        LocationReading {
            lat: f64::NAN,
            lon: 0.0,
            accuracy_m: 1.0,
            fix_age_ms: 0,
            source: LocationSource::Gnss,
        },
        LocationReading {
            lat: 0.0,
            lon: -180.000_1,
            accuracy_m: 1.0,
            fix_age_ms: 0,
            source: LocationSource::Network,
        },
        LocationReading {
            lat: 0.0,
            lon: 180.000_1,
            accuracy_m: 1.0,
            fix_age_ms: 0,
            source: LocationSource::Network,
        },
        LocationReading {
            lat: 0.0,
            lon: f64::INFINITY,
            accuracy_m: 1.0,
            fix_age_ms: 0,
            source: LocationSource::Network,
        },
        LocationReading {
            lat: 0.0,
            lon: 0.0,
            accuracy_m: -0.001,
            fix_age_ms: 0,
            source: LocationSource::CallerSupplied,
        },
        LocationReading {
            lat: 0.0,
            lon: 0.0,
            accuracy_m: f64::NAN,
            fix_age_ms: 0,
            source: LocationSource::CallerSupplied,
        },
    ];
    for reading in invalid_cases {
        assert!(reading.validate().is_err());
    }
}

#[test]
fn location_reading_refuse_beyond_ceiling_boundary_emits_precision_ceiling_error() {
    let reading = LocationReading {
        lat: 44.576_1,
        lon: -91.225_4,
        accuracy_m: 100.0,
        fix_age_ms: 500,
        source: LocationSource::Network,
    };

    assert_eq!(reading.refuse_beyond_ceiling(100.0), Ok(()));
    assert_eq!(reading.refuse_beyond_ceiling(250.0), Ok(()));

    let refused = reading.refuse_beyond_ceiling(99.999);
    assert_eq!(refused, Err(CapError::precision_ceiling()));
    if let Err(err) = refused {
        assert_eq!(err.code(), "outside_ceiling");
        assert_eq!(err.reason().map(String::as_str), Some("precision_ceiling"));
    }
}
