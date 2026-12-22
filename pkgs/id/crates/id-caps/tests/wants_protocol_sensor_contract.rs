//! Contract tests for `WANTS_PROTOCOL.md` section 3b: sensor capability
//! classification, consent seams, location/speech wire formats, and
//! `loc.watch` subscription interval and event shapes.
//!
//! Refs #20792, #20785, #28216, #2341, #2344.

use id_caps::world_caps::{
    CapError, LocationConsent, LocationReading, LocationSource, MIN_LOC_WATCH_INTERVAL_MS,
    SpeechCaptureConsent, SpeechMicrophone, is_sensor_cap, loc_watch_reading_event,
    loc_watch_revocation_event, parse_loc_watch_interval_ms,
};
use proptest::prelude::*;
use serde_json::{Value, json};

#[test]
fn sensor_cap_classification_matches_wants_protocol_catalog() {
    for sensor_cap in [
        "loc.position",
        "loc.watch",
        "loc.anything_future",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert!(
            is_sensor_cap(sensor_cap),
            "{sensor_cap} must be classified as a sensor capability"
        );
    }

    for non_sensor_cap in [
        "speech.synthesize",
        "device.info",
        "layout.inspect",
        "clock.now",
        "http.fetch",
        "kv.get",
        "loc",
        "",
    ] {
        assert!(
            !is_sensor_cap(non_sensor_cap),
            "{non_sensor_cap} must not be classified as a sensor capability"
        );
    }
}

#[test]
fn location_source_wire_names_parse_and_serde_roundtrip() -> Result<(), String> {
    let cases = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];

    for (source, expected_wire) in cases {
        assert_eq!(source.as_str(), expected_wire);
        assert_eq!(LocationSource::parse(expected_wire), Some(source));

        let serialized = serde_json::to_string(&source)
            .map_err(|err| format!("failed to serialize {expected_wire}: {err}"))?;
        assert_eq!(serialized, format!("\"{expected_wire}\""));

        let deserialized: LocationSource = serde_json::from_str(&serialized)
            .map_err(|err| format!("failed to deserialize {serialized}: {err}"))?;
        assert_eq!(deserialized, source);
    }

    for unknown in ["", "GNSS", "gps", "wifi", "caller-supplied", "unknown"] {
        assert_eq!(LocationSource::parse(unknown), None);
    }

    Ok(())
}

#[test]
fn location_reading_validate_enforces_exact_coordinate_and_accuracy_bounds() -> Result<(), String> {
    let valid_boundaries = [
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
            accuracy_m: 5000.0,
            fix_age_ms: u64::MAX,
            source: LocationSource::Ip,
        },
        LocationReading {
            lat: 0.0,
            lon: 0.0,
            accuracy_m: 12.5,
            fix_age_ms: 250,
            source: LocationSource::Network,
        },
    ];

    for reading in valid_boundaries {
        assert!(reading.validate().is_ok(), "expected valid: {reading:?}");
    }

    let invalid_cases = [
        (-90.0001, 0.0, 1.0, "lat out of range"),
        (90.0001, 0.0, 1.0, "lat out of range"),
        (f64::NAN, 0.0, 1.0, "lat out of range"),
        (f64::INFINITY, 0.0, 1.0, "lat out of range"),
        (f64::NEG_INFINITY, 0.0, 1.0, "lat out of range"),
        (0.0, -180.0001, 1.0, "lon out of range"),
        (0.0, 180.0001, 1.0, "lon out of range"),
        (0.0, f64::NAN, 1.0, "lon out of range"),
        (0.0, f64::INFINITY, 1.0, "lon out of range"),
        (0.0, f64::NEG_INFINITY, 1.0, "lon out of range"),
        (0.0, 0.0, -0.0001, "accuracy_m out of range"),
        (0.0, 0.0, f64::NAN, "accuracy_m out of range"),
        (0.0, 0.0, f64::INFINITY, "accuracy_m out of range"),
        (0.0, 0.0, f64::NEG_INFINITY, "accuracy_m out of range"),
    ];

    for (lat, lon, accuracy_m, expected_fragment) in invalid_cases {
        let reading = LocationReading {
            lat,
            lon,
            accuracy_m,
            fix_age_ms: 10,
            source: LocationSource::CallerSupplied,
        };
        let Err(err) = reading.validate() else {
            return Err(format!(
                "expected validation failure for ({lat}, {lon}, {accuracy_m})"
            ));
        };
        assert!(
            err.to_string().contains(expected_fragment),
            "unexpected error '{err}' for ({lat}, {lon}, {accuracy_m})"
        );
    }

    Ok(())
}

#[test]
fn location_reading_wire_json_has_exact_five_keys() -> Result<(), String> {
    let reading = LocationReading {
        lat: 44.5819,
        lon: -91.2243,
        accuracy_m: 8.5,
        fix_age_ms: 120,
        source: LocationSource::Gnss,
    };

    let wire = reading.to_json();
    let Some(obj) = wire.as_object() else {
        return Err("LocationReading::to_json must return a JSON object".into());
    };
    assert_eq!(obj.len(), 5);
    assert_eq!(
        wire,
        json!({
            "lat": 44.5819,
            "lon": -91.2243,
            "accuracy_m": 8.5,
            "fix_age_ms": 120,
            "source": "gnss",
        })
    );

    Ok(())
}

#[test]
fn location_reading_precision_ceiling_accepts_equal_and_refuses_coarser() {
    let reading = LocationReading {
        lat: 45.0,
        lon: -93.0,
        accuracy_m: 25.0,
        fix_age_ms: 50,
        source: LocationSource::Network,
    };

    assert_eq!(reading.refuse_beyond_ceiling(25.0), Ok(()));
    assert_eq!(reading.refuse_beyond_ceiling(100.0), Ok(()));
    assert_eq!(
        reading.refuse_beyond_ceiling(24.999),
        Err(CapError::precision_ceiling())
    );
}

#[test]
fn consent_and_microphone_seams_map_to_stable_cap_errors() {
    assert_eq!(LocationConsent::Granted.refusal(), None);
    assert_eq!(
        LocationConsent::ConsentRequired.refusal(),
        Some(CapError::consent_required())
    );
    assert_eq!(
        LocationConsent::OsPermissionDenied.refusal(),
        Some(CapError::os_permission_denied())
    );

    assert_eq!(SpeechCaptureConsent::Granted.refusal(), None);
    assert_eq!(
        SpeechCaptureConsent::ConsentRequired.refusal(),
        Some(CapError::consent_required())
    );

    assert_eq!(SpeechMicrophone::Available.refusal(), None);
    assert_eq!(
        SpeechMicrophone::Unavailable.refusal(),
        Some(CapError::device_lacks_affordance())
    );
}

#[test]
fn sensor_cap_error_constructors_carry_stable_wire_codes_and_reasons() {
    let cases = [
        (
            CapError::consent_required(),
            "cap_denied",
            "consent_required",
        ),
        (
            CapError::os_permission_denied(),
            "cap_denied",
            "os_permission_denied",
        ),
        (
            CapError::precision_ceiling(),
            "outside_ceiling",
            "precision_ceiling",
        ),
        (CapError::no_fix(), "failed", "no_fix"),
        (
            CapError::device_lacks_affordance(),
            "unknown_cap",
            "device_lacks_affordance",
        ),
        (CapError::asr_unavailable(), "failed", "asr_unavailable"),
    ];

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
    }
}

#[test]
fn parse_loc_watch_interval_enforces_floor_and_syntax() -> Result<(), String> {
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:5000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:60000"),
        Ok(60_000)
    );

    for bad_spec in [
        "loc.position",
        "loc.watch.extra",
        "loc.watch:",
        "loc.watch:abc",
        "loc.watch:-5000",
        "loc.watch:4999",
        "loc.watch:0",
    ] {
        let result = parse_loc_watch_interval_ms(bad_spec);
        let Err(err) = result else {
            return Err(format!("expected bad_args for '{bad_spec}'"));
        };
        assert_eq!(err.code(), "bad_args", "wrong code for '{bad_spec}'");
        assert!(
            err.reason().is_some(),
            "expected advisory reason for '{bad_spec}'"
        );
    }

    Ok(())
}

#[test]
fn loc_watch_wire_events_match_declared_json_shapes() -> Result<(), String> {
    let revocation: Value = serde_json::from_str(&loc_watch_revocation_event())
        .map_err(|err| format!("invalid revocation event JSON: {err}"))?;
    assert_eq!(
        revocation,
        json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn",
        })
    );

    let reading = LocationReading {
        lat: 37.7749,
        lon: -122.4194,
        accuracy_m: 15.0,
        fix_age_ms: 500,
        source: LocationSource::CallerSupplied,
    };
    let delivery: Value = serde_json::from_str(&loc_watch_reading_event(&reading))
        .map_err(|err| format!("invalid reading event JSON: {err}"))?;
    let Some(obj) = delivery.as_object() else {
        return Err("loc_watch_reading_event must serialize as a JSON object".into());
    };
    assert_eq!(obj.len(), 6);
    assert_eq!(
        delivery,
        json!({
            "cap": "loc.watch",
            "lat": 37.7749,
            "lon": -122.4194,
            "accuracy_m": 15.0,
            "fix_age_ms": 500,
            "source": "caller_supplied",
        })
    );

    Ok(())
}

fn arb_location_source() -> impl Strategy<Value = LocationSource> {
    prop_oneof![
        Just(LocationSource::Gnss),
        Just(LocationSource::Network),
        Just(LocationSource::Ip),
        Just(LocationSource::CallerSupplied),
    ]
}

proptest! {
    #[test]
    fn valid_location_readings_validate_serialize_and_respect_ceiling(
        lat in -90.0_f64..=90.0_f64,
        lon in -180.0_f64..=180.0_f64,
        accuracy_m in 0.0_f64..=100_000.0_f64,
        fix_age_ms in any::<u64>(),
        source in arb_location_source(),
    ) {
        let reading = LocationReading {
            lat,
            lon,
            accuracy_m,
            fix_age_ms,
            source,
        };

        prop_assert!(reading.validate().is_ok());

        let wire = reading.to_json();
        let obj = wire.as_object();
        prop_assert!(obj.is_some());
        if let Some(map) = obj {
            prop_assert_eq!(map.len(), 5);
            prop_assert_eq!(
                map.get("source").and_then(Value::as_str),
                Some(source.as_str())
            );
            prop_assert_eq!(
                map.get("fix_age_ms").and_then(Value::as_u64),
                Some(fix_age_ms)
            );
        }

        prop_assert_eq!(reading.refuse_beyond_ceiling(accuracy_m), Ok(()));
        if accuracy_m > 1e-9 {
            prop_assert_eq!(
                reading.refuse_beyond_ceiling(accuracy_m * 0.5),
                Err(CapError::precision_ceiling())
            );
        }
    }

    #[test]
    fn loc_watch_interval_at_or_above_floor_parses_exact_value(
        ms in MIN_LOC_WATCH_INTERVAL_MS..=86_400_000_u64
    ) {
        let spec = format!("loc.watch:{ms}");
        prop_assert_eq!(parse_loc_watch_interval_ms(&spec), Ok(ms));
    }
}
