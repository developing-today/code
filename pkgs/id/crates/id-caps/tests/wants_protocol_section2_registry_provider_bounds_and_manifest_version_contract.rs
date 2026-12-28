//! Contract tests locking `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`,
//! subsections `2.1` and `2.2`) against the `PROVIDER_REGISTRY` manifest bounds,
//! `DeviceManifest` v1 version/section validation, and `LocationReading`
//! range/ceiling enforcement in `id_caps::world_caps`.

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION, DeviceManifest, LocationReading,
    LocationSource, MAX_ARGS_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOBS,
    MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    MAX_EVENT_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES,
    MAX_KV_KEY_BYTES, MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_PENDING_FORMS,
    MAX_PENDING_SCHEDULES, MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_HORIZON_MS,
    MAX_SCHEDULE_ID_BYTES, MAX_TICK_INTERVALS, PROVIDER_REGISTRY, ProviderBound, ProviderSide,
};
use serde_json::json;

fn assert_registry_bounds(cap: &str, expected: &[ProviderBound]) {
    let manifest = PROVIDER_REGISTRY.get(cap);
    assert!(manifest.is_some(), "expected {cap} in PROVIDER_REGISTRY");
    if let Some(m) = manifest {
        assert_eq!(m.bounds, expected, "bounds mismatch for {cap}");
    }
}

#[test]
fn section2_1_registry_bounds_match_framing_and_subscription_limits() {
    assert_registry_bounds(
        "time.tick",
        &[
            ProviderBound::Items(MAX_TICK_INTERVALS),
            ProviderBound::WorldLimit("min_tick_ms"),
        ],
    );
    assert_registry_bounds("loc.watch", &[ProviderBound::Items(MAX_LOC_WATCHES)]);
    assert_registry_bounds(
        "form.present",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_PENDING_FORMS),
        ],
    );
    assert_registry_bounds(
        "form.cancel",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_PENDING_FORMS),
        ],
    );
    assert_registry_bounds(
        "form.result",
        &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
    );
}

#[test]
fn section2_2_registry_bounds_match_provider_specific_limits() {
    assert_registry_bounds(
        "chat.history",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_CHAT_HISTORY_LINES),
        ],
    );
    assert_registry_bounds(
        "records.read",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_RECORDS_RESULT_PAGE_BYTES),
        ],
    );
    assert_registry_bounds(
        "kv.get",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
            ProviderBound::ResponseBytes(MAX_KV_VALUE_BYTES),
        ],
    );
    assert_registry_bounds(
        "kv.set",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
            ProviderBound::Items(MAX_KV_ENTRIES),
        ],
    );
    assert_registry_bounds(
        "kv.delete",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
        ],
    );
    assert_registry_bounds(
        "blob.put",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_BLOBS),
        ],
    );
    assert_registry_bounds(
        "blob.get",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
            ProviderBound::ResponseBytes(MAX_BLOB_ENCODED_BYTES),
        ],
    );
    assert_registry_bounds(
        "blob.delete",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
        ],
    );
    assert_registry_bounds(
        "http.fetch",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
            ProviderBound::ResponseBytes(MAX_HTTP_FETCH_RESPONSE_BYTES),
        ],
    );
    assert_registry_bounds(
        "schedule.at",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
            ProviderBound::Items(MAX_PENDING_SCHEDULES),
            ProviderBound::HorizonMillis(MAX_SCHEDULE_HORIZON_MS),
        ],
    );
    assert_registry_bounds(
        "schedule.cancel",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
        ],
    );
}

#[test]
fn section2_2_client_provider_bounds_and_reserved_namespace_contract() {
    assert_registry_bounds(
        "client.file.read",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ],
    );
    assert_registry_bounds(
        "client.notify",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ],
    );

    for name in ["client.file.read", "client.notify"] {
        assert!(name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        let manifest = PROVIDER_REGISTRY.get(name);
        assert!(manifest.is_some());
        if let Some(m) = manifest {
            assert_eq!(m.side, ProviderSide::Client);
            assert_eq!(m.side_contract_violation(), None);
        }
    }
}

#[test]
fn section2_2_device_manifest_version_and_section_validation_contract() {
    let valid_wire = json!({
        "manifest": {"v": DEVICE_MANIFEST_VERSION},
        "display": {"kind": "pixel"},
        "input": {"keys": 8},
        "sensors": {},
        "audio": {"out": "pcm"},
        "network": {"transport": "lan"}
    });
    let parsed = DeviceManifest::from_json(&valid_wire);
    assert!(parsed.is_ok());
    if let Ok(manifest) = parsed {
        assert_eq!(manifest.to_json(), valid_wire);
    }

    // Unsupported or missing manifest.v refused with bad_args.
    for bad_version in [
        json!(0),
        json!(DEVICE_MANIFEST_VERSION + 1),
        json!("1"),
        json!(null),
    ] {
        let mut wire = valid_wire.clone();
        wire["manifest"]["v"] = bad_version;
        let err = DeviceManifest::from_json(&wire);
        assert!(err.is_err());
        if let Err(cap_err) = err {
            assert_eq!(cap_err.code(), "bad_args");
        }
    }

    // Non-object section refused with bad_args.
    for section in ["display", "input", "sensors", "audio", "network"] {
        let mut non_obj = valid_wire.clone();
        non_obj[section] = json!([]);
        let err = DeviceManifest::from_json(&non_obj);
        assert!(err.is_err());
        if let Err(cap_err) = err {
            assert_eq!(cap_err.code(), "bad_args");
        }
    }

    // requested_version defaults to DEVICE_MANIFEST_VERSION when omitted, accepts 1, rejects others.
    assert_eq!(
        DeviceManifest::requested_version(&json!({})),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    assert_eq!(
        DeviceManifest::requested_version(&json!({"v": DEVICE_MANIFEST_VERSION})),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    for bad_req in [
        json!({"v": 0}),
        json!({"v": 2}),
        json!({"v": 1.0}),
        json!({"v": "1"}),
    ] {
        let err = DeviceManifest::requested_version(&bad_req);
        assert!(err.is_err());
        if let Err(cap_err) = err {
            assert_eq!(cap_err.code(), "bad_args");
        }
    }
}

#[test]
fn section2_location_reading_range_and_precision_ceiling_contract() {
    let valid = LocationReading {
        lat: 44.5819,
        lon: -91.2246,
        accuracy_m: 15.0,
        fix_age_ms: 250,
        source: LocationSource::Gnss,
    };
    assert!(valid.validate().is_ok());
    assert!(valid.refuse_beyond_ceiling(15.0).is_ok());
    assert!(valid.refuse_beyond_ceiling(25.0).is_ok());

    let refused = valid.refuse_beyond_ceiling(14.9);
    assert!(refused.is_err());
    if let Err(cap_err) = refused {
        assert_eq!(cap_err.code(), "outside_ceiling");
        assert_eq!(
            cap_err.reason().map(String::as_str),
            Some("precision_ceiling")
        );
    }

    // Out-of-range coordinates or negative/non-finite accuracy rejected.
    let bad_cases = [
        LocationReading {
            lat: 90.1,
            ..valid.clone()
        },
        LocationReading {
            lat: -90.1,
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
            lat: f64::NAN,
            ..valid.clone()
        },
        LocationReading {
            lon: f64::INFINITY,
            ..valid.clone()
        },
        LocationReading {
            accuracy_m: f64::NAN,
            ..valid
        },
    ];
    for case in bad_cases {
        assert!(case.validate().is_err());
    }
}
