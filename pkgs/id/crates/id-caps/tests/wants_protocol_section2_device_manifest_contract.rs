//! Section 2.2 (`device.info` / `DEVICE_MANIFEST_VERSION`) and Section 3
//! (`LocationReading::validate`) wire-schema contract tests binding
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Locks down:
//! - `DEVICE_MANIFEST_VERSION == 1` and `DeviceManifest::to_json` /
//!   `DeviceManifest::from_json` round-tripping across all 5 required JSON
//!   object sections (`display`, `input`, `sensors`, `audio`, `network`),
//! - `DeviceManifest::from_json` `bad_args` refusals for missing/non-integer/
//!   unsupported `manifest.v`, missing sections, and non-object sections,
//! - `DeviceManifest::requested_version` default-to-v1 behavior and `bad_args`
//!   refusals for non-unsigned-integer or unsupported `v` arguments,
//! - `LocationReading::validate` finite and inclusive range bounds for `lat`
//!   (`-90.0..=90.0`), `lon` (`-180.0..=180.0`), and `accuracy_m` (`>= 0.0`).

use id_caps::world_caps::{
    CapError, DEVICE_MANIFEST_VERSION, DeviceManifest, LocationReading, LocationSource,
};
use serde_json::{Value, json};

fn sample_manifest() -> DeviceManifest {
    DeviceManifest {
        display: json!({ "kind": "pixel", "width": 128, "height": 64 }),
        input: json!({ "keys": 8, "encoder": true }),
        sensors: json!({ "gnss": { "accuracy_m": 5 } }),
        audio: json!({ "out": "pcm", "in": null }),
        network: json!({ "transport": "mqtt" }),
    }
}

#[test]
fn device_manifest_round_trips_and_enforces_v1_wire_shape() -> Result<(), String> {
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);

    let manifest = sample_manifest();
    let wire = manifest.to_json();
    assert_eq!(wire["manifest"], json!({ "v": DEVICE_MANIFEST_VERSION }));
    assert_eq!(wire["display"], manifest.display);
    assert_eq!(wire["input"], manifest.input);
    assert_eq!(wire["sensors"], manifest.sensors);
    assert_eq!(wire["audio"], manifest.audio);
    assert_eq!(wire["network"], manifest.network);

    let decoded = DeviceManifest::from_json(&wire)
        .map_err(|err| format!("valid v1 manifest rejected: {err:?}"))?;
    assert_eq!(decoded, manifest);
    Ok(())
}

#[test]
fn device_manifest_from_json_rejects_bad_versions_missing_or_non_object_sections() {
    let base = sample_manifest().to_json();

    // Missing or non-u64 manifest.v -> "device manifest carries no version".
    for bad_version in [
        json!({
            "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {}
        }),
        json!({
            "manifest": {},
            "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {}
        }),
        json!({
            "manifest": { "v": "1" },
            "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {}
        }),
        json!({
            "manifest": { "v": 1.0 },
            "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {}
        }),
    ] {
        assert_eq!(
            DeviceManifest::from_json(&bad_version),
            Err(CapError::bad_args_with(
                "device manifest carries no version"
            )),
            "expected missing-version refusal for {bad_version}"
        );
    }

    // Unsupported unsigned integer version -> "unsupported device manifest version".
    for wrong_v in [0u64, 2u64, 99u64] {
        let mut doc = base.clone();
        doc["manifest"] = json!({ "v": wrong_v });
        assert_eq!(
            DeviceManifest::from_json(&doc),
            Err(CapError::bad_args_with(
                "unsupported device manifest version"
            )),
            "expected unsupported-version refusal for v={wrong_v}"
        );
    }

    // Missing or non-object section for each of the 5 required sections.
    for section in ["display", "input", "sensors", "audio", "network"] {
        let mut missing = base.clone();
        if let Some(obj) = missing.as_object_mut() {
            obj.remove(section);
        }
        assert_eq!(
            DeviceManifest::from_json(&missing),
            Err(CapError::bad_args_with(format!(
                "device manifest is missing section {section}"
            ))),
            "expected missing-section refusal for {section}"
        );

        for non_obj in [
            Value::Null,
            json!([]),
            json!("text"),
            json!(42),
            json!(true),
        ] {
            let mut bad_sec = base.clone();
            bad_sec[section] = non_obj.clone();
            assert_eq!(
                DeviceManifest::from_json(&bad_sec),
                Err(CapError::bad_args_with(format!(
                    "device manifest section {section} is not an object"
                ))),
                "expected non-object refusal for {section}={non_obj}"
            );
        }
    }
}

#[test]
fn device_manifest_requested_version_defaults_to_v1_and_refuses_invalid_v() {
    // Omitted v defaults to DEVICE_MANIFEST_VERSION (1).
    assert_eq!(
        DeviceManifest::requested_version(&Value::Null),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    assert_eq!(
        DeviceManifest::requested_version(&json!({})),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    assert_eq!(
        DeviceManifest::requested_version(&json!({ "v": DEVICE_MANIFEST_VERSION })),
        Ok(DEVICE_MANIFEST_VERSION)
    );

    // Non-u64 v -> "device.info v is not an unsigned integer".
    for bad_type in [
        json!({ "v": "1" }),
        json!({ "v": null }),
        json!({ "v": true }),
        json!({ "v": -1 }),
        json!({ "v": 1.5 }),
    ] {
        assert_eq!(
            DeviceManifest::requested_version(&bad_type),
            Err(CapError::bad_args_with(
                "device.info v is not an unsigned integer"
            )),
            "expected non-u64 refusal for {bad_type}"
        );
    }

    // Unsupported unsigned integer v -> "unsupported device manifest version".
    for wrong_v in [0u64, 2u64] {
        assert_eq!(
            DeviceManifest::requested_version(&json!({ "v": wrong_v })),
            Err(CapError::bad_args_with(
                "unsupported device manifest version"
            )),
            "expected unsupported-version refusal for v={wrong_v}"
        );
    }
}

#[test]
fn location_reading_validate_enforces_finite_and_inclusive_coordinate_bounds() {
    let valid_bounds = [(-90.0, -180.0, 0.0), (90.0, 180.0, 0.0), (0.0, 0.0, 15.5)];
    for (lat, lon, accuracy_m) in valid_bounds {
        let reading = LocationReading {
            lat,
            lon,
            accuracy_m,
            fix_age_ms: 0,
            source: LocationSource::Gnss,
        };
        assert!(
            reading.validate().is_ok(),
            "expected valid reading for ({lat}, {lon}, {accuracy_m})"
        );
    }

    let invalid_cases = [
        (-90.0001, 0.0, 1.0),
        (90.0001, 0.0, 1.0),
        (f64::NAN, 0.0, 1.0),
        (f64::INFINITY, 0.0, 1.0),
        (0.0, -180.0001, 1.0),
        (0.0, 180.0001, 1.0),
        (0.0, f64::NAN, 1.0),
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
            fix_age_ms: 100,
            source: LocationSource::Network,
        };
        assert!(
            reading.validate().is_err(),
            "expected invalid reading rejection for ({lat}, {lon}, {accuracy_m})"
        );
    }
}
