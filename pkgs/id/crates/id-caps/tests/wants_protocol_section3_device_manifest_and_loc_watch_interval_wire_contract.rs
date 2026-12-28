//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`Response Events and Error Codes`):
//! `DeviceManifest` v1 wire parsing/versioning and `result_event` error encoding,
//! `parse_loc_watch_interval_ms` with `subscription_refused_event`, and exact
//! `loc_watch_reading_event` / `loc_watch_revocation_event` wire shapes.

use anyhow::{Result, bail};
use id_caps::world_caps::{
    DEVICE_MANIFEST_VERSION, DeviceManifest, LocationReading, LocationSource,
    MIN_LOC_WATCH_INTERVAL_MS, loc_watch_reading_event, loc_watch_revocation_event,
    parse_loc_watch_interval_ms, result_event, subscription_refused_event,
};
use serde_json::{Value, json};

#[test]
fn device_manifest_round_trip_and_bad_args_wire_results() -> Result<()> {
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);

    let manifest = DeviceManifest {
        display: json!({"kind": "pixel", "width": 128}),
        input: json!({"keys": 8}),
        sensors: json!({"gnss": true}),
        audio: json!({"out": "pcm"}),
        network: json!({"transport": "mqtt"}),
    };
    let wire = manifest.to_json();
    assert_eq!(wire["manifest"]["v"], 1);
    let parsed = match DeviceManifest::from_json(&wire) {
        Ok(m) => m,
        Err(err) => bail!(
            "expected valid manifest, got {}: {:?}",
            err.code(),
            err.reason()
        ),
    };
    assert_eq!(parsed, manifest);

    // Invalid manifest payloads must return CapError::bad_args with an advisory reason
    // that serializes cleanly through result_event.
    let invalid_payloads = [
        json!({"display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {}}),
        json!({"manifest": {"v": 2}, "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {}}),
        json!({"manifest": {"v": 1}, "display": {}, "input": {}, "sensors": {}, "audio": {}}),
        json!({"manifest": {"v": 1}, "display": "not-an-object", "input": {}, "sensors": {}, "audio": {}, "network": {}}),
    ];
    for (idx, payload) in invalid_payloads.iter().enumerate() {
        let err = match DeviceManifest::from_json(payload) {
            Ok(_) => bail!("expected bad_args for invalid payload #{idx}"),
            Err(err) => err,
        };
        assert_eq!(err.code(), "bad_args");
        assert!(err.reason().is_some());

        let ev_raw = result_event("dev-info", Err(err));
        let ev: Value = serde_json::from_str(&ev_raw)?;
        assert_eq!(ev["cap"], "result");
        assert_eq!(ev["id"], "dev-info");
        assert_eq!(ev["ok"], false);
        assert_eq!(ev["error"], "bad_args");
        assert!(ev["reason"].is_string());
    }

    // requested_version defaults to 1, accepts v=1, and rejects non-integer or unsupported v.
    assert_eq!(DeviceManifest::requested_version(&json!({})), Ok(1));
    assert_eq!(DeviceManifest::requested_version(&json!({"v": 1})), Ok(1));
    for bad_args in [json!({"v": "1"}), json!({"v": 2}), json!({"v": -1})] {
        let err = match DeviceManifest::requested_version(&bad_args) {
            Ok(v) => bail!("expected bad_args for {bad_args}, got {v}"),
            Err(err) => err,
        };
        assert_eq!(err.code(), "bad_args");
        assert!(err.reason().is_some());
    }
    Ok(())
}

#[test]
fn loc_watch_interval_parser_and_subscription_refused_event_wire_contract() -> Result<()> {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);
    assert_eq!(parse_loc_watch_interval_ms("loc.watch"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:15000"), Ok(15_000));

    let invalid_specs = [
        "time.tick:1000",
        "loc.watch_extra",
        "loc.watch:fast",
        "loc.watch:4999",
    ];
    for spec in invalid_specs {
        let err = match parse_loc_watch_interval_ms(spec) {
            Ok(ms) => bail!("expected bad_args for {spec}, got {ms}"),
            Err(err) => err,
        };
        assert_eq!(err.code(), "bad_args");
        assert!(err.reason().is_some());

        let raw = subscription_refused_event(spec, &err);
        let parsed: Value = serde_json::from_str(&raw)?;
        assert_eq!(parsed["cap"], "subscription");
        assert_eq!(parsed["spec"], spec);
        assert_eq!(parsed["ok"], false);
        assert_eq!(parsed["error"], "bad_args");
        assert!(parsed["reason"].is_string());
    }
    Ok(())
}

#[test]
fn loc_watch_reading_and_revocation_events_match_section3_wire_shapes() -> Result<()> {
    let reading = LocationReading {
        lat: 44.58,
        lon: -91.22,
        accuracy_m: 12.5,
        fix_age_ms: 400,
        source: LocationSource::Gnss,
    };
    let reading_raw = loc_watch_reading_event(&reading);
    let reading_json: Value = serde_json::from_str(&reading_raw)?;
    assert_eq!(reading_json["cap"], "loc.watch");
    assert_eq!(reading_json["fix_age_ms"], 400);
    assert_eq!(reading_json["source"], "gnss");
    if let Some(obj) = reading_json.as_object() {
        assert_eq!(obj.len(), 6);
        for key in ["cap", "lat", "lon", "accuracy_m", "fix_age_ms", "source"] {
            assert!(obj.contains_key(key));
        }
    } else {
        bail!("expected JSON object for loc_watch_reading_event");
    }

    let revoked_raw = loc_watch_revocation_event();
    let revoked_json: Value = serde_json::from_str(&revoked_raw)?;
    assert_eq!(
        revoked_json,
        json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        })
    );
    Ok(())
}
