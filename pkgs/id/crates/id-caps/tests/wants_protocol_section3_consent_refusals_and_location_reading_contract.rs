//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`## 3. Response Events and Error Codes`):
//! sensor/microphone consent refusal mappings (`LocationConsent`, `SpeechCaptureConsent`,
//! `SpeechMicrophone`), `LocationReading` range/ceiling validation and `LocationSource`
//! round-tripping, `loc.watch` wire events, and exact `MAX_EVENT_BYTES` overflow replacement.

use id_caps::world_caps::{
    CapError, LocationConsent, LocationReading, LocationSource, MAX_EVENT_BYTES,
    SpeechCaptureConsent, SpeechMicrophone, loc_watch_reading_event, loc_watch_revocation_event,
    result_event, subscription_refused_event,
};

#[test]
fn sensor_and_microphone_consent_enums_map_to_section3_refusals() {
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

    if let Some(err) = SpeechMicrophone::Unavailable.refusal() {
        let wire = subscription_refused_event("speech.capture", &err);
        let parsed = serde_json::from_str::<serde_json::Value>(&wire);
        assert!(parsed.is_ok());
        if let Ok(val) = parsed {
            assert_eq!(val["cap"], "subscription");
            assert_eq!(val["spec"], "speech.capture");
            assert_eq!(val["ok"], false);
            assert_eq!(val["error"], "unknown_cap");
            assert_eq!(val["reason"], "device_lacks_affordance");
        }
    }
}

#[test]
fn location_reading_validate_and_precision_ceiling_boundaries() {
    let base = LocationReading {
        lat: 44.5819,
        lon: -91.2260,
        accuracy_m: 15.0,
        fix_age_ms: 250,
        source: LocationSource::Gnss,
    };
    assert!(base.validate().is_ok());
    assert!(base.refuse_beyond_ceiling(15.0).is_ok());
    assert!(base.refuse_beyond_ceiling(100.0).is_ok());
    assert_eq!(
        base.refuse_beyond_ceiling(14.9),
        Err(CapError::precision_ceiling())
    );

    let polar_bounds = LocationReading {
        lat: -90.0,
        lon: 180.0,
        accuracy_m: 0.0,
        fix_age_ms: 0,
        source: LocationSource::CallerSupplied,
    };
    assert!(polar_bounds.validate().is_ok());

    let bad_readings = [
        LocationReading { lat: 90.1, ..base },
        LocationReading { lat: -90.1, ..base },
        LocationReading {
            lat: f64::NAN,
            ..base
        },
        LocationReading {
            lon: 180.1,
            ..base
        },
        LocationReading {
            lon: f64::INFINITY,
            ..base
        },
        LocationReading {
            accuracy_m: -0.1,
            ..base
        },
        LocationReading {
            accuracy_m: f64::NAN,
            ..base
        },
    ];
    for bad in bad_readings {
        assert!(bad.validate().is_err());
    }
}

#[test]
fn location_source_roundtrip_and_loc_watch_wire_events() {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire_name) in sources {
        assert_eq!(source.as_str(), wire_name);
        assert_eq!(LocationSource::parse(wire_name), Some(source));

        let reading = LocationReading {
            lat: 0.0,
            lon: 0.0,
            accuracy_m: 5.0,
            fix_age_ms: 42,
            source,
        };
        let event_json = loc_watch_reading_event(&reading);
        let parsed = serde_json::from_str::<serde_json::Value>(&event_json);
        assert!(parsed.is_ok());
        if let Ok(val) = parsed {
            assert_eq!(val["cap"], "loc.watch");
            assert_eq!(val["lat"], 0.0);
            assert_eq!(val["lon"], 0.0);
            assert_eq!(val["accuracy_m"], 5.0);
            assert_eq!(val["fix_age_ms"], 42);
            assert_eq!(val["source"], wire_name);
        }
    }
    assert_eq!(LocationSource::parse("gps"), None);
    assert_eq!(LocationSource::parse(""), None);

    let revoked = loc_watch_revocation_event();
    let parsed_revoked = serde_json::from_str::<serde_json::Value>(&revoked);
    assert!(parsed_revoked.is_ok());
    if let Ok(val) = parsed_revoked {
        assert_eq!(val["cap"], "loc.watch");
        assert_eq!(val["event"], "revoked");
        assert_eq!(val["reason"], "consent_withdrawn");
    }
}

#[test]
fn result_event_enforces_exact_max_event_bytes_boundary() {
    let empty_envelope = result_event("req-size", Ok(serde_json::json!("")));
    let pad_len = MAX_EVENT_BYTES.saturating_sub(empty_envelope.len());

    let at_limit = result_event("req-size", Ok(serde_json::json!("a".repeat(pad_len))));
    assert_eq!(at_limit.len(), MAX_EVENT_BYTES);
    let parsed_ok = serde_json::from_str::<serde_json::Value>(&at_limit);
    assert!(parsed_ok.is_ok());
    if let Ok(val) = parsed_ok {
        assert_eq!(val["cap"], "result");
        assert_eq!(val["id"], "req-size");
        assert_eq!(val["ok"], true);
    }

    let over_limit = result_event("req-size", Ok(serde_json::json!("a".repeat(pad_len + 1))));
    let parsed_err = serde_json::from_str::<serde_json::Value>(&over_limit);
    assert!(parsed_err.is_ok());
    if let Ok(val) = parsed_err {
        assert_eq!(val["cap"], "result");
        assert_eq!(val["id"], "req-size");
        assert_eq!(val["ok"], false);
        assert_eq!(val["error"], "result_too_large");
        assert!(val.get("reason").is_none());
    }
}
