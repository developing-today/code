//! Contract tests for the `device.info` capability manifest wire format
//! (`DeviceManifest` and `DEVICE_MANIFEST_VERSION` in `id_caps::world_caps`,
//! #2338).
//!
//! Verifies:
//! - `device.info` registration in `PROVIDER_REGISTRY` (`Request`, `Included`,
//!   `Host`, `RequiredScope::Join`),
//! - `DeviceManifest::to_json` / `from_json` exact 6-key wire shape and
//!   round-trip fidelity,
//! - strict `CapError::bad_args` refusal codes & advisory reasons for missing
//!   or unsupported `manifest.v`, missing sections, and non-object sections,
//! - `DeviceManifest::requested_version` default/accepted/refused behavior,
//! - end-to-end `result_event` envelope round-trip and `proptest!` invariants.

use id_caps::world_caps::{
    CapError, DEVICE_MANIFEST_VERSION, DefaultCeiling, DeviceManifest, PROVIDER_REGISTRY,
    ProviderKind, ProviderSide, RequiredScope, result_event,
};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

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
fn device_info_provider_manifest_and_version_constant_match_contract() {
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);

    let entry = PROVIDER_REGISTRY.get("device.info");
    assert!(
        entry.is_some(),
        "device.info must be registered in PROVIDER_REGISTRY"
    );
    if let Some(manifest) = entry {
        assert_eq!(manifest.kind, ProviderKind::Request);
        assert_eq!(manifest.default_ceiling, DefaultCeiling::Included);
        assert_eq!(manifest.side, ProviderSide::Host);
        assert_eq!(manifest.required_scope, RequiredScope::Join);
        assert_eq!(manifest.side_contract_violation(), None);
    }
}

#[test]
fn device_manifest_to_json_and_from_json_round_trip_wire_shape() {
    let manifest = sample_manifest();
    let wire = manifest.to_json();

    if let Some(obj) = wire.as_object() {
        assert_eq!(obj.len(), 6);
        assert_eq!(
            obj.get("manifest"),
            Some(&json!({ "v": DEVICE_MANIFEST_VERSION }))
        );
        assert_eq!(obj.get("display"), Some(&manifest.display));
        assert_eq!(obj.get("input"), Some(&manifest.input));
        assert_eq!(obj.get("sensors"), Some(&manifest.sensors));
        assert_eq!(obj.get("audio"), Some(&manifest.audio));
        assert_eq!(obj.get("network"), Some(&manifest.network));
    } else {
        assert!(
            wire.is_object(),
            "DeviceManifest::to_json must return a JSON object"
        );
    }

    assert_eq!(DeviceManifest::from_json(&wire), Ok(manifest.clone()));

    // Verify wire round-trip inside a `result_event` envelope.
    let event_json = result_event("d1", Ok(wire));
    let parsed: Result<Value, _> = serde_json::from_str(&event_json);
    assert!(parsed.is_ok(), "result_event output must be valid JSON");
    if let Ok(envelope) = parsed {
        assert_eq!(envelope.get("cap"), Some(&json!("result")));
        assert_eq!(envelope.get("id"), Some(&json!("d1")));
        assert_eq!(envelope.get("ok"), Some(&json!(true)));
        if let Some(val) = envelope.get("value") {
            assert_eq!(DeviceManifest::from_json(val), Ok(manifest));
        } else {
            assert!(
                envelope.get("value").is_some(),
                "result envelope must carry value"
            );
        }
    }
}

#[test]
fn device_manifest_from_json_rejects_bad_version_and_invalid_sections() {
    let base = sample_manifest().to_json();

    // Missing manifest or version.
    for bad_ver in [
        json!({ "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {} }),
        json!({ "manifest": {}, "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {} }),
        json!({ "manifest": { "v": "1" }, "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {} }),
        json!({ "manifest": { "v": null }, "display": {}, "input": {}, "sensors": {}, "audio": {}, "network": {} }),
    ] {
        assert_eq!(
            DeviceManifest::from_json(&bad_ver),
            Err(CapError::bad_args_with(
                "device manifest carries no version"
            ))
        );
    }

    // Unsupported numeric versions.
    for unsupported in [0u64, 2, 99, u64::MAX] {
        let mut mutated = base.clone();
        if let Some(obj) = mutated.as_object_mut() {
            obj.insert(String::from("manifest"), json!({ "v": unsupported }));
        }
        assert_eq!(
            DeviceManifest::from_json(&mutated),
            Err(CapError::bad_args_with(
                "unsupported device manifest version"
            ))
        );
    }

    // Missing or non-object sections.
    for section_name in ["display", "input", "sensors", "audio", "network"] {
        let mut missing = base.clone();
        if let Some(obj) = missing.as_object_mut() {
            obj.remove(section_name);
        }
        assert_eq!(
            DeviceManifest::from_json(&missing),
            Err(CapError::bad_args_with(format!(
                "device manifest is missing section {section_name}"
            )))
        );

        for non_obj in [
            json!(null),
            json!([]),
            json!("text"),
            json!(42),
            json!(true),
        ] {
            let mut wrong_type = base.clone();
            if let Some(obj) = wrong_type.as_object_mut() {
                obj.insert(String::from(section_name), non_obj);
            }
            assert_eq!(
                DeviceManifest::from_json(&wrong_type),
                Err(CapError::bad_args_with(format!(
                    "device manifest section {section_name} is not an object"
                )))
            );
        }
    }
}

#[test]
fn device_manifest_requested_version_defaults_accepts_v1_and_refuses_others() {
    assert_eq!(
        DeviceManifest::requested_version(&json!(null)),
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

    for non_u64 in [
        json!(null),
        json!(-1),
        json!("1"),
        json!(true),
        json!([]),
        json!({}),
        json!(1.5),
    ] {
        assert_eq!(
            DeviceManifest::requested_version(&json!({ "v": non_u64 })),
            Err(CapError::bad_args_with(
                "device.info v is not an unsigned integer"
            ))
        );
    }

    for unsupported in [0u64, 2, 7, u64::MAX] {
        assert_eq!(
            DeviceManifest::requested_version(&json!({ "v": unsupported })),
            Err(CapError::bad_args_with(
                "unsupported device manifest version"
            ))
        );
    }
}

proptest! {
    #[test]
    fn arbitrary_object_sections_round_trip_and_unsupported_versions_fail(
        k_disp in "[a-z]{1,8}",
        k_in in "[a-z]{1,8}",
        k_sens in "[a-z]{1,8}",
        k_aud in "[a-z]{1,8}",
        k_net in "[a-z]{1,8}",
        v_num in 0u64..10_000u64,
        bad_v in (2u64..1_000_000u64),
    ) {
        let mk_obj = |k: String, n: u64| {
            let mut m = Map::new();
            m.insert(k, json!(n));
            Value::Object(m)
        };
        let manifest = DeviceManifest {
            display: mk_obj(k_disp, v_num),
            input: mk_obj(k_in, v_num),
            sensors: mk_obj(k_sens, v_num),
            audio: mk_obj(k_aud, v_num),
            network: mk_obj(k_net, v_num),
        };
        let wire = manifest.to_json();
        prop_assert_eq!(DeviceManifest::from_json(&wire), Ok(manifest));

        let bad_req = json!({ "v": bad_v });
        prop_assert_eq!(
            DeviceManifest::requested_version(&bad_req),
            Err(CapError::bad_args_with("unsupported device manifest version"))
        );
    }
}
