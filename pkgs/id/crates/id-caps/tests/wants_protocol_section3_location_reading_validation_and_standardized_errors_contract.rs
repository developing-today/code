//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3 (lines 171-232):
//! `LocationSource` / `LocationReading` validation and `loc.watch` event wire
//! shapes, all 7 stable `CapErrorCode` wire codes, all 6 `*_with` advisory
//! constructors, and all 7 standardized `CapError` advisory constructors.

use id_caps::world_caps::{
    CapError, LocationReading, LocationSource, loc_watch_reading_event, loc_watch_revocation_event,
    result_event, subscription_refused_event,
};

#[test]
fn location_source_wire_names_and_parse_roundtrip_match_section3() {
    let cases = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire) in cases {
        assert_eq!(source.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(source));
    }
    assert_eq!(LocationSource::parse("gps"), None);
    assert_eq!(LocationSource::parse(""), None);
}

#[test]
fn location_reading_validation_and_loc_watch_events_match_section3() {
    let valid_min = LocationReading {
        lat: -90.0,
        lon: -180.0,
        accuracy_m: 0.0,
        fix_age_ms: 0,
        source: LocationSource::Gnss,
    };
    assert!(valid_min.validate().is_ok());

    let valid_max = LocationReading {
        lat: 90.0,
        lon: 180.0,
        accuracy_m: 12.5,
        fix_age_ms: 420,
        source: LocationSource::CallerSupplied,
    };
    assert!(valid_max.validate().is_ok());

    let invalid_cases = [
        LocationReading {
            lat: 90.1,
            ..valid_min
        },
        LocationReading {
            lat: -90.1,
            ..valid_min
        },
        LocationReading {
            lat: f64::NAN,
            ..valid_min
        },
        LocationReading {
            lat: f64::INFINITY,
            ..valid_min
        },
        LocationReading {
            lon: 180.1,
            ..valid_min
        },
        LocationReading {
            lon: -180.1,
            ..valid_min
        },
        LocationReading {
            accuracy_m: -0.1,
            ..valid_min
        },
        LocationReading {
            accuracy_m: f64::NAN,
            ..valid_min
        },
    ];
    for bad in invalid_cases {
        assert!(bad.validate().is_err());
    }

    let reading_json = valid_max.to_json();
    assert_eq!(reading_json["lat"], 90.0);
    assert_eq!(reading_json["lon"], 180.0);
    assert_eq!(reading_json["accuracy_m"], 12.5);
    assert_eq!(reading_json["fix_age_ms"], 420);
    assert_eq!(reading_json["source"], "caller_supplied");
    assert!(reading_json.get("cap").is_none());

    let watch_wire = loc_watch_reading_event(&valid_max);
    let parsed_watch = serde_json::from_str::<serde_json::Value>(&watch_wire);
    assert!(parsed_watch.is_ok());
    if let Ok(val) = parsed_watch {
        assert_eq!(val["cap"], "loc.watch");
        assert_eq!(val["lat"], 90.0);
        assert_eq!(val["lon"], 180.0);
        assert_eq!(val["accuracy_m"], 12.5);
        assert_eq!(val["fix_age_ms"], 420);
        assert_eq!(val["source"], "caller_supplied");
        if let Some(obj) = val.as_object() {
            assert_eq!(obj.len(), 6);
        }
    }

    let revoke_wire = loc_watch_revocation_event();
    let parsed_revoke = serde_json::from_str::<serde_json::Value>(&revoke_wire);
    assert!(parsed_revoke.is_ok());
    if let Ok(val) = parsed_revoke {
        assert_eq!(val["cap"], "loc.watch");
        assert_eq!(val["event"], "revoked");
        assert_eq!(val["reason"], "consent_withdrawn");
        if let Some(obj) = val.as_object() {
            assert_eq!(obj.len(), 3);
        }
    }
}

#[test]
fn seven_stable_error_codes_and_six_custom_reason_constructors_match_section3() {
    let bare_cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    for (err, expected_code) in bare_cases {
        assert_eq!(err.code(), expected_code);
        assert!(err.reason().is_none());
        let wire = result_event("req-bare", Err(err));
        let parsed = serde_json::from_str::<serde_json::Value>(&wire);
        assert!(parsed.is_ok());
        if let Ok(val) = parsed {
            assert_eq!(val["cap"], "result");
            assert_eq!(val["id"], "req-bare");
            assert_eq!(val["ok"], false);
            assert_eq!(val["error"], expected_code);
            assert!(val.get("reason").is_none());
        }
    }

    let with_cases = [
        (
            CapError::denied_with("custom_denied"),
            "cap_denied",
            "custom_denied",
        ),
        (
            CapError::unknown_with("custom_unknown"),
            "unknown_cap",
            "custom_unknown",
        ),
        (
            CapError::bad_args_with("custom_bad_args"),
            "bad_args",
            "custom_bad_args",
        ),
        (
            CapError::failed_with("custom_failed"),
            "failed",
            "custom_failed",
        ),
        (
            CapError::actor_denied_with("restarted"),
            "actor_denied",
            "restarted",
        ),
        (
            CapError::outside_ceiling_with("custom_ceiling"),
            "outside_ceiling",
            "custom_ceiling",
        ),
    ];
    for (err, expected_code, expected_reason) in with_cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let sub_wire = subscription_refused_event("loc.watch:5000", &err);
        let parsed_sub = serde_json::from_str::<serde_json::Value>(&sub_wire);
        assert!(parsed_sub.is_ok());
        if let Ok(val) = parsed_sub {
            assert_eq!(val["cap"], "subscription");
            assert_eq!(val["spec"], "loc.watch:5000");
            assert_eq!(val["ok"], false);
            assert_eq!(val["error"], expected_code);
            assert_eq!(val["reason"], expected_reason);
        }

        let res_wire = result_event("req-with", Err(err));
        let parsed_res = serde_json::from_str::<serde_json::Value>(&res_wire);
        assert!(parsed_res.is_ok());
        if let Ok(val) = parsed_res {
            assert_eq!(val["cap"], "result");
            assert_eq!(val["id"], "req-with");
            assert_eq!(val["ok"], false);
            assert_eq!(val["error"], expected_code);
            assert_eq!(val["reason"], expected_reason);
        }
    }
}

#[test]
fn seven_standardized_advisory_constructors_match_section3_table() {
    let standardized = [
        (
            CapError::device_lacks_affordance(),
            "unknown_cap",
            "device_lacks_affordance",
        ),
        (CapError::asr_unavailable(), "failed", "asr_unavailable"),
        (
            CapError::consent_required(),
            "cap_denied",
            "consent_required",
        ),
        (
            CapError::isolation_boundary_violation(),
            "cap_denied",
            "isolation_boundary_violation",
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
    ];
    for (err, expected_code, expected_reason) in standardized {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
        let wire = result_event("req-std", Err(err));
        let parsed = serde_json::from_str::<serde_json::Value>(&wire);
        assert!(parsed.is_ok());
        if let Ok(val) = parsed {
            assert_eq!(val["cap"], "result");
            assert_eq!(val["id"], "req-std");
            assert_eq!(val["ok"], false);
            assert_eq!(val["error"], expected_code);
            assert_eq!(val["reason"], expected_reason);
        }
    }
}
