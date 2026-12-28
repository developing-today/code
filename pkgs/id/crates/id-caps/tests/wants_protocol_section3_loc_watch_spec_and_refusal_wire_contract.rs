//! Contract tests pinning `WANTS_PROTOCOL.md` §3 refusal wire formatting for
//! `parse_loc_watch_interval_ms` diagnostics, `LocationConsent` /
//! `SpeechCaptureConsent` / `SpeechMicrophone` refusal mappings,
//! `LocationReading` validation and `precision_ceiling` refusal boundaries,
//! and `CapsReport` serde defaults with `UNKNOWN_CAP_USAGE_KEY`.

use std::collections::BTreeMap;

use id_caps::world_caps::{
    CapError, CapUsage, CapsReport, LocationConsent, LocationReading, LocationSource,
    MIN_LOC_WATCH_INTERVAL_MS, SpeechCaptureConsent, SpeechMicrophone, UNKNOWN_CAP_USAGE_KEY,
    parse_loc_watch_interval_ms, result_event, subscription_refused_event,
};
use serde_json::{Map, Value, json};

fn parse_object(raw: &str, context: &str) -> Result<Map<String, Value>, String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|err| format!("{context}: invalid JSON: {err}"))?;
    match parsed {
        Value::Object(map) => Ok(map),
        other => Err(format!("{context}: expected JSON object, got {other}")),
    }
}

#[test]
fn section3_parse_loc_watch_interval_ms_refusals_serialize_exact_subscription_wire_events()
-> Result<(), String> {
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:60000"), Ok(60_000));
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:18446744073709551615"),
        Ok(u64::MAX)
    );

    let refusal_cases = [
        ("loc.watch:4999", "loc.watch interval below the floor"),
        ("loc.watch:0", "loc.watch interval below the floor"),
        ("loc.watch:", "loc.watch interval is not a number"),
        ("loc.watch:abc", "loc.watch interval is not a number"),
        ("loc.watch:-1", "loc.watch interval is not a number"),
        (
            "loc.watch:18446744073709551616",
            "loc.watch interval is not a number",
        ),
        ("loc.position", "not a loc.watch spec"),
        ("loc.watch_extra", "not a loc.watch spec"),
        ("loc.watch.5000", "not a loc.watch spec"),
        ("", "not a loc.watch spec"),
    ];

    for (spec, expected_reason) in refusal_cases {
        let outcome = parse_loc_watch_interval_ms(spec);
        assert_eq!(outcome, Err(CapError::bad_args_with(expected_reason)));
        if let Err(err) = outcome {
            let wire = subscription_refused_event(spec, &err);
            let obj = parse_object(&wire, spec)?;
            assert_eq!(obj.len(), 5);
            assert_eq!(obj.get("cap"), Some(&json!("subscription")));
            assert_eq!(obj.get("spec"), Some(&json!(spec)));
            assert_eq!(obj.get("ok"), Some(&json!(false)));
            assert_eq!(obj.get("error"), Some(&json!("bad_args")));
            assert_eq!(obj.get("reason"), Some(&json!(expected_reason)));
        }
    }

    Ok(())
}

#[test]
fn section3_consent_and_microphone_refusals_serialize_exact_five_key_result_events()
-> Result<(), String> {
    assert!(LocationConsent::Granted.refusal().is_none());
    assert!(SpeechCaptureConsent::Granted.refusal().is_none());
    assert!(SpeechMicrophone::Available.refusal().is_none());

    let refusals = [
        (
            "loc-consent",
            LocationConsent::ConsentRequired.refusal(),
            "cap_denied",
            "consent_required",
        ),
        (
            "loc-os-denied",
            LocationConsent::OsPermissionDenied.refusal(),
            "cap_denied",
            "os_permission_denied",
        ),
        (
            "speech-consent",
            SpeechCaptureConsent::ConsentRequired.refusal(),
            "cap_denied",
            "consent_required",
        ),
        (
            "speech-no-mic",
            SpeechMicrophone::Unavailable.refusal(),
            "unknown_cap",
            "device_lacks_affordance",
        ),
    ];

    for (id, refusal, expected_code, expected_reason) in refusals {
        assert!(refusal.is_some(), "expected refusal for `{id}`");
        if let Some(err) = refusal {
            assert_eq!(err.code(), expected_code);
            assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
            let wire = result_event(id, Err(err));
            let obj = parse_object(&wire, id)?;
            assert_eq!(obj.len(), 5);
            assert_eq!(obj.get("cap"), Some(&json!("result")));
            assert_eq!(obj.get("id"), Some(&json!(id)));
            assert_eq!(obj.get("ok"), Some(&json!(false)));
            assert_eq!(obj.get("error"), Some(&json!(expected_code)));
            assert_eq!(obj.get("reason"), Some(&json!(expected_reason)));
        }
    }

    Ok(())
}

#[test]
fn section3_location_reading_validate_and_precision_ceiling_refusal_wire() -> Result<(), String> {
    let valid_boundary = LocationReading {
        lat: -90.0,
        lon: 180.0,
        accuracy_m: 0.0,
        fix_age_ms: 0,
        source: LocationSource::Gnss,
    };
    assert!(valid_boundary.validate().is_ok());
    assert_eq!(valid_boundary.refuse_beyond_ceiling(0.0), Ok(()));

    let exact_ceiling = LocationReading {
        lat: 90.0,
        lon: -180.0,
        accuracy_m: 25.0,
        fix_age_ms: 1_500,
        source: LocationSource::Network,
    };
    assert!(exact_ceiling.validate().is_ok());
    assert_eq!(exact_ceiling.refuse_beyond_ceiling(25.0), Ok(()));

    let too_imprecise = exact_ceiling.refuse_beyond_ceiling(24.5);
    assert_eq!(too_imprecise, Err(CapError::precision_ceiling()));
    if let Err(err) = too_imprecise {
        let wire = result_event("loc-1", Err(err));
        let obj = parse_object(&wire, "precision_ceiling wire")?;
        assert_eq!(obj.len(), 5);
        assert_eq!(obj.get("cap"), Some(&json!("result")));
        assert_eq!(obj.get("id"), Some(&json!("loc-1")));
        assert_eq!(obj.get("ok"), Some(&json!(false)));
        assert_eq!(obj.get("error"), Some(&json!("outside_ceiling")));
        assert_eq!(obj.get("reason"), Some(&json!("precision_ceiling")));
    }

    let invalid_readings = [
        LocationReading {
            lat: 90.1,
            lon: 0.0,
            accuracy_m: 5.0,
            fix_age_ms: 10,
            source: LocationSource::Ip,
        },
        LocationReading {
            lat: f64::NAN,
            lon: 0.0,
            accuracy_m: 5.0,
            fix_age_ms: 10,
            source: LocationSource::Ip,
        },
        LocationReading {
            lat: 0.0,
            lon: -180.1,
            accuracy_m: 5.0,
            fix_age_ms: 10,
            source: LocationSource::CallerSupplied,
        },
        LocationReading {
            lat: 0.0,
            lon: f64::INFINITY,
            accuracy_m: 5.0,
            fix_age_ms: 10,
            source: LocationSource::CallerSupplied,
        },
        LocationReading {
            lat: 0.0,
            lon: 0.0,
            accuracy_m: -0.1,
            fix_age_ms: 10,
            source: LocationSource::Gnss,
        },
        LocationReading {
            lat: 0.0,
            lon: 0.0,
            accuracy_m: f64::NEG_INFINITY,
            fix_age_ms: 10,
            source: LocationSource::Gnss,
        },
    ];

    for reading in invalid_readings {
        assert!(reading.validate().is_err());
    }

    Ok(())
}

#[test]
fn section3_caps_report_roundtrips_unknown_bucket_and_defaults_omitted_fields()
-> Result<(), String> {
    let legacy_json = json!({
        "granted": ["time.now"],
        "requested": ["time.now", "bogus.cap"],
        "missing": ["bogus.cap"],
        "usage": {
            "time.now": { "allowed": 3, "denied": 0 },
            "<unknown>": { "allowed": 0, "denied": 2 }
        },
        "policy": "deny",
        "catalog": ["time.now"]
    });

    let decoded: CapsReport = serde_json::from_value(legacy_json)
        .map_err(|err| format!("failed to deserialize legacy CapsReport: {err}"))?;
    assert!(decoded.ceiling.is_empty());
    assert!(decoded.effective.is_empty());
    assert_eq!(decoded.view_failures, 0);
    assert_eq!(
        decoded.usage.get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 2
        })
    );

    let mut usage = BTreeMap::new();
    usage.insert(
        UNKNOWN_CAP_USAGE_KEY.to_owned(),
        CapUsage {
            allowed: 0,
            denied: 5,
        },
    );
    let full = CapsReport {
        granted: vec![String::from("chat.say")],
        requested: vec![String::from("chat.say")],
        missing: Vec::new(),
        usage,
        policy: String::from("grant-on-use"),
        catalog: vec![String::from("chat.say")],
        ceiling: vec![String::from("chat.say")],
        effective: vec![String::from("chat.say")],
        view_failures: 2,
    };

    let encoded = serde_json::to_string(&full)
        .map_err(|err| format!("failed to serialize CapsReport: {err}"))?;
    let roundtripped: CapsReport = serde_json::from_str(&encoded)
        .map_err(|err| format!("failed to roundtrip CapsReport: {err}"))?;
    assert_eq!(roundtripped, full);

    Ok(())
}
