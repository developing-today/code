//! Contract tests locking `WANTS_PROTOCOL.md` Section 3 ("Response Events and
//! Error Codes") against `id_caps::world_caps` error constructors, oversized
//! refusal event asymmetry, `LocationReading`/`LocationSource` validation and
//! wire encoding, and `CapsReport`/`CapUsage` serde compatibility.
//!
//! Refs #2341, Refs #534, Refs #838, Refs #20792.

use std::collections::BTreeMap;

use id_caps::world_caps::{
    CapError, CapUsage, CapsReport, LocationReading, LocationSource, MAX_EVENT_BYTES, result_event,
    subscription_refused_event,
};
use serde_json::Value;

fn parse_json(raw: &str, label: &str) -> Result<Value, String> {
    serde_json::from_str(raw).map_err(|err| format!("{label}: invalid JSON ({err})"))
}

#[test]
fn parameterized_cap_error_constructors_and_empty_reason_wire_encoding() -> Result<(), String> {
    let cases = [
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
            CapError::actor_denied_with("custom_actor_denied"),
            "actor_denied",
            "custom_actor_denied",
        ),
        (
            CapError::outside_ceiling_with("custom_ceiling"),
            "outside_ceiling",
            "custom_ceiling",
        ),
    ];

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let res_raw = result_event("req-1", Err(err.clone()));
        let res_val = parse_json(&res_raw, expected_code)?;
        assert_eq!(res_val["cap"], "result");
        assert_eq!(res_val["id"], "req-1");
        assert_eq!(res_val["ok"], false);
        assert_eq!(res_val["error"], expected_code);
        assert_eq!(res_val["reason"], expected_reason);

        let sub_raw = subscription_refused_event("time.tick:1000", &err);
        let sub_val = parse_json(&sub_raw, expected_code)?;
        assert_eq!(sub_val["cap"], "subscription");
        assert_eq!(sub_val["spec"], "time.tick:1000");
        assert_eq!(sub_val["ok"], false);
        assert_eq!(sub_val["error"], expected_code);
        assert_eq!(sub_val["reason"], expected_reason);
    }

    // Empty-string advisory reason is preserved on the wire (`Some("")` emits `"reason":""`).
    let empty_reason = CapError::bad_args_with("");
    assert_eq!(empty_reason.reason().map(String::as_str), Some(""));
    let empty_res = parse_json(
        &result_event("req-empty", Err(empty_reason.clone())),
        "empty_res",
    )?;
    assert_eq!(empty_res["reason"], "");
    let empty_sub = parse_json(
        &subscription_refused_event("players", &empty_reason),
        "empty_sub",
    )?;
    assert_eq!(empty_sub["reason"], "");

    // `result_too_large` has no advisory reason.
    let too_large = CapError::result_too_large();
    assert_eq!(too_large.code(), "result_too_large");
    assert_eq!(too_large.reason(), None);

    Ok(())
}

#[test]
fn oversized_error_reason_enforced_by_result_event_but_not_subscription_refused_event()
-> Result<(), String> {
    let huge_reason = "x".repeat(MAX_EVENT_BYTES + 256);
    let err = CapError::failed_with(huge_reason);

    // `result_event` replaces any serialized payload exceeding `MAX_EVENT_BYTES`
    // (including an `Err(CapError)` with an oversized advisory reason) with a
    // bare `result_too_large` refusal and no `"reason"` key.
    let res_raw = result_event("req-big-err", Err(err.clone()));
    assert!(res_raw.len() <= MAX_EVENT_BYTES);
    let res_val = parse_json(&res_raw, "oversized_err_result")?;
    assert_eq!(res_val["cap"], "result");
    assert_eq!(res_val["id"], "req-big-err");
    assert_eq!(res_val["ok"], false);
    assert_eq!(res_val["error"], "result_too_large");
    assert!(res_val.get("reason").is_none());

    // `subscription_refused_event` does not apply a `MAX_EVENT_BYTES` cap;
    // it emits the full advisory reason verbatim.
    let sub_raw = subscription_refused_event("loc.watch:1000", &err);
    assert!(sub_raw.len() > MAX_EVENT_BYTES);
    let sub_val = parse_json(&sub_raw, "oversized_err_sub")?;
    assert_eq!(sub_val["cap"], "subscription");
    assert_eq!(sub_val["spec"], "loc.watch:1000");
    assert_eq!(sub_val["ok"], false);
    assert_eq!(sub_val["error"], "failed");
    assert_eq!(
        sub_val["reason"].as_str().map(str::len),
        Some(MAX_EVENT_BYTES + 256)
    );

    Ok(())
}

#[test]
fn location_source_and_reading_validation_boundaries() -> Result<(), String> {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];

    for (variant, wire) in sources {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(variant));

        let serialized = serde_json::to_string(&variant)
            .map_err(|err| format!("serialize LocationSource ({err})"))?;
        assert_eq!(serialized, format!("\"{wire}\""));
        let roundtrip: LocationSource = serde_json::from_str(&serialized)
            .map_err(|err| format!("deserialize LocationSource ({err})"))?;
        assert_eq!(roundtrip, variant);
    }

    assert_eq!(LocationSource::parse(""), None);
    assert_eq!(LocationSource::parse("GNSS"), None);
    assert_eq!(LocationSource::parse("gps"), None);

    // Exact inclusive range boundaries are accepted.
    let valid_edges = [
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
            accuracy_m: 25.5,
            fix_age_ms: 1500,
            source: LocationSource::CallerSupplied,
        },
    ];
    for reading in valid_edges {
        assert!(reading.validate().is_ok());
        assert_eq!(reading.refuse_beyond_ceiling(reading.accuracy_m), Ok(()));
    }

    // Out-of-range and non-finite coordinates or negative accuracy are rejected.
    let invalid_cases = [
        (90.001, 0.0, 1.0),
        (-90.001, 0.0, 1.0),
        (f64::NAN, 0.0, 1.0),
        (f64::INFINITY, 0.0, 1.0),
        (0.0, 180.001, 1.0),
        (0.0, -180.001, 1.0),
        (0.0, f64::NEG_INFINITY, 1.0),
        (0.0, 0.0, -0.001),
        (0.0, 0.0, f64::NAN),
        (0.0, 0.0, f64::INFINITY),
    ];
    for (lat, lon, accuracy_m) in invalid_cases {
        let reading = LocationReading {
            lat,
            lon,
            accuracy_m,
            fix_age_ms: 10,
            source: LocationSource::Network,
        };
        assert!(reading.validate().is_err());
    }

    Ok(())
}

#[test]
fn caps_report_and_usage_serde_backwards_compatibility() -> Result<(), String> {
    assert_eq!(
        CapUsage::default(),
        CapUsage {
            allowed: 0,
            denied: 0
        }
    );

    // Pre-ceiling reports omitting `ceiling`, `effective`, and `view_failures`
    // must deserialize cleanly via `#[serde(default)]`.
    let legacy_json = r#"{
        "granted": ["time.now"],
        "requested": ["time.now", "loc.position"],
        "missing": ["loc.position"],
        "usage": {
            "time.now": {"allowed": 3, "denied": 0},
            "<unknown>": {"allowed": 0, "denied": 2}
        },
        "policy": "deny",
        "catalog": ["time.now", "loc.position"]
    }"#;

    let decoded: CapsReport = serde_json::from_str(legacy_json)
        .map_err(|err| format!("deserialize legacy CapsReport ({err})"))?;
    assert_eq!(decoded.granted, vec!["time.now"]);
    assert_eq!(decoded.missing, vec!["loc.position"]);
    assert_eq!(decoded.policy, "deny");
    assert_eq!(
        decoded.usage.get("<unknown>"),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );
    assert!(decoded.ceiling.is_empty());
    assert!(decoded.effective.is_empty());
    assert_eq!(decoded.view_failures, 0);

    // Full round-trip with populated optional fields.
    let mut usage = BTreeMap::new();
    usage.insert(
        String::from("time.now"),
        CapUsage {
            allowed: 5,
            denied: 1,
        },
    );
    let full = CapsReport {
        granted: vec![String::from("time.now")],
        requested: vec![String::from("time.now")],
        missing: Vec::new(),
        usage,
        policy: String::from("grant-on-use"),
        catalog: vec![String::from("time.now")],
        ceiling: vec![String::from("time.now")],
        effective: vec![String::from("time.now")],
        view_failures: 4,
    };
    let encoded =
        serde_json::to_string(&full).map_err(|err| format!("serialize CapsReport ({err})"))?;
    let roundtrip: CapsReport =
        serde_json::from_str(&encoded).map_err(|err| format!("deserialize CapsReport ({err})"))?;
    assert_eq!(roundtrip, full);

    Ok(())
}
