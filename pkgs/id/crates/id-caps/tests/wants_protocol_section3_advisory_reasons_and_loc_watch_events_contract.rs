//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`## 3. Response Events and Error Codes`):
//! all 7 standardized `CapError` advisory `"reason"` constructors, `LocationReading`
//! range/ceiling validation and wire JSON, plus `loc.watch` reading and revocation events.

use id_caps::world_caps::{
    CapError, LocationReading, LocationSource, loc_watch_reading_event, loc_watch_revocation_event,
    result_event,
};

#[test]
fn cap_error_standardized_advisory_reasons_match_section3_table() {
    let cases = [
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

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let wire = result_event("req-reason", Err(err));
        let parsed = serde_json::from_str::<serde_json::Value>(&wire);
        assert!(parsed.is_ok());
        if let Ok(val) = parsed {
            assert_eq!(val["cap"], "result");
            assert_eq!(val["id"], "req-reason");
            assert_eq!(val["ok"], false);
            assert_eq!(val["error"], expected_code);
            assert_eq!(val["reason"], expected_reason);
        }
    }

    let plain_wire = result_event("req-plain", Err(CapError::denied()));
    let parsed_plain = serde_json::from_str::<serde_json::Value>(&plain_wire);
    assert!(parsed_plain.is_ok());
    if let Ok(val) = parsed_plain {
        assert_eq!(val["error"], "cap_denied");
        assert!(val.get("reason").is_none());
    }
}

#[test]
fn location_source_and_reading_validation_and_precision_ceiling() {
    for (src, wire_name) in [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ] {
        assert_eq!(src.as_str(), wire_name);
        assert_eq!(LocationSource::parse(wire_name), Some(src));
    }
    assert_eq!(LocationSource::parse("bluetooth"), None);

    let valid = LocationReading {
        lat: 44.5791,
        lon: -91.2271,
        accuracy_m: 12.5,
        fix_age_ms: 400,
        source: LocationSource::Gnss,
    };
    assert!(valid.validate().is_ok());
    assert!(valid.refuse_beyond_ceiling(12.5).is_ok());
    assert_eq!(
        valid.refuse_beyond_ceiling(10.0),
        Err(CapError::precision_ceiling())
    );

    for invalid in [
        LocationReading {
            lat: 90.1,
            ..valid.clone()
        },
        LocationReading {
            lat: -90.1,
            ..valid.clone()
        },
        LocationReading {
            lat: f64::NAN,
            ..valid.clone()
        },
        LocationReading {
            lon: 180.1,
            ..valid.clone()
        },
        LocationReading {
            lon: -180.1,
            ..valid.clone()
        },
        LocationReading {
            accuracy_m: -0.1,
            ..valid.clone()
        },
        LocationReading {
            accuracy_m: f64::INFINITY,
            ..valid
        },
    ] {
        assert!(invalid.validate().is_err());
    }
}

#[test]
fn loc_watch_reading_and_revocation_event_wire_shapes() {
    let reading = LocationReading {
        lat: 37.7749,
        lon: -122.4194,
        accuracy_m: 8.0,
        fix_age_ms: 250,
        source: LocationSource::Network,
    };

    let event_json = loc_watch_reading_event(&reading);
    let parsed = serde_json::from_str::<serde_json::Value>(&event_json);
    assert!(parsed.is_ok());
    if let Ok(val) = parsed {
        assert_eq!(val["cap"], "loc.watch");
        assert_eq!(val["lat"], 37.7749);
        assert_eq!(val["lon"], -122.4194);
        assert_eq!(val["accuracy_m"], 8.0);
        assert_eq!(val["fix_age_ms"], 250);
        assert_eq!(val["source"], "network");
    }

    let revoked_json = loc_watch_revocation_event();
    let parsed_revoked = serde_json::from_str::<serde_json::Value>(&revoked_json);
    assert!(parsed_revoked.is_ok());
    if let Ok(val) = parsed_revoked {
        assert_eq!(val["cap"], "loc.watch");
        assert_eq!(val["event"], "revoked");
        assert_eq!(val["reason"], "consent_withdrawn");
    }
}
