//! Contract tests for `WANTS_PROTOCOL.md` Section 3:
//! sensor consent refusals (`LocationConsent`, `SpeechCaptureConsent`,
//! `SpeechMicrophone`), `LocationSource`/`LocationReading` wire shapes and
//! precision ceiling, `parse_loc_watch_interval_ms`, `loc_watch_reading_event`,
//! `loc_watch_revocation_event`, and `is_sensor_cap`.

use id_caps::world_caps::{
    CapError, LocationConsent, LocationReading, LocationSource, MIN_LOC_WATCH_INTERVAL_MS,
    SpeechCaptureConsent, SpeechMicrophone, is_sensor_cap, loc_watch_reading_event,
    loc_watch_revocation_event, parse_loc_watch_interval_ms,
};
use serde_json::{Value, json};

#[test]
fn sensor_consent_and_microphone_refusal_mappings_match_section3() {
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
fn location_source_round_trips_and_reading_validation_and_precision_ceiling() {
    for (src, wire) in [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ] {
        assert_eq!(src.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(src));
    }
    assert_eq!(LocationSource::parse("gps"), None);

    let reading = LocationReading {
        lat: 44.5819,
        lon: -91.2265,
        accuracy_m: 12.5,
        fix_age_ms: 250,
        source: LocationSource::Gnss,
    };
    assert!(reading.validate().is_ok());
    assert_eq!(reading.refuse_beyond_ceiling(12.5), Ok(()));
    assert_eq!(reading.refuse_beyond_ceiling(50.0), Ok(()));
    assert_eq!(
        reading.refuse_beyond_ceiling(10.0),
        Err(CapError::precision_ceiling())
    );

    assert_eq!(
        reading.to_json(),
        json!({
            "lat": 44.5819,
            "lon": -91.2265,
            "accuracy_m": 12.5,
            "fix_age_ms": 250u64,
            "source": "gnss"
        })
    );

    // Out-of-range coordinates or negative/non-finite accuracy are rejected.
    let bad_lat = LocationReading {
        lat: 90.1,
        ..reading
    };
    assert!(bad_lat.validate().is_err());

    let bad_lon = LocationReading {
        lon: -180.5,
        ..reading
    };
    assert!(bad_lon.validate().is_err());

    let bad_acc = LocationReading {
        accuracy_m: -0.1,
        ..reading
    };
    assert!(bad_acc.validate().is_err());

    let nan_lat = LocationReading {
        lat: f64::NAN,
        ..reading
    };
    assert!(nan_lat.validate().is_err());
}

#[test]
fn loc_watch_interval_parser_and_wire_events_match_section3() {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);
    assert_eq!(parse_loc_watch_interval_ms("loc.watch"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:15000"), Ok(15_000));

    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:4999")
            .err()
            .map(|e| e.code()),
        Some("bad_args")
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:fast")
            .err()
            .map(|e| e.code()),
        Some("bad_args")
    );
    assert_eq!(
        parse_loc_watch_interval_ms("time.tick:5000")
            .err()
            .map(|e| e.code()),
        Some("bad_args")
    );

    let reading = LocationReading {
        lat: 44.5819,
        lon: -91.2265,
        accuracy_m: 8.0,
        fix_age_ms: 100,
        source: LocationSource::Network,
    };
    let delivery_raw = loc_watch_reading_event(&reading);
    assert_eq!(
        serde_json::from_str::<Value>(&delivery_raw).ok(),
        Some(json!({
            "cap": "loc.watch",
            "lat": 44.5819,
            "lon": -91.2265,
            "accuracy_m": 8.0,
            "fix_age_ms": 100u64,
            "source": "network"
        }))
    );

    let revoked_raw = loc_watch_revocation_event();
    assert_eq!(
        serde_json::from_str::<Value>(&revoked_raw).ok(),
        Some(json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        }))
    );
}

#[test]
fn is_sensor_cap_matches_section3_step5_enumeration() {
    for sensor in [
        "loc.position",
        "loc.watch",
        "loc.future",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert!(is_sensor_cap(sensor));
    }

    for non_sensor in [
        "speech.synthesize",
        "layout.inspect.page",
        "layout.inspect.pages",
        "time.now",
        "chat.say",
        "device.info",
    ] {
        assert!(!is_sensor_cap(non_sensor));
    }
}
