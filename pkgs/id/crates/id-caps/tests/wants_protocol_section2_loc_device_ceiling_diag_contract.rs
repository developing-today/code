//! Contract tests pinning `WANTS_PROTOCOL.md` §2 validation diagnostics,
//! derived-limit invariants, and precedence rules:
//! - `LocationReading::validate` field-check ordering (`lat` -> `lon` ->
//!   `accuracy_m`) and `refuse_beyond_ceiling` inclusive equality boundary.
//! - `DeviceManifest::from_json` version-before-sections and 5-section order
//!   (`display` -> `input` -> `sensors` -> `audio` -> `network`), plus
//!   `requested_version` exact `DEVICE_MANIFEST_VERSION` diagnostics.
//! - `validate_ceiling_names` wildcard-before-unknown precedence vs
//!   `validate_grant_names`, and §2.2 cross-limit budget invariants.
//!
//! (`Refs #838`, `Refs #2338`, `Refs #2341`, `Refs #10930`, `Refs #20792`).

use anyhow::{Result, bail, ensure};
use id_caps::world_caps::{
    CapError, DEVICE_MANIFEST_VERSION, DeviceManifest, LocationReading, LocationSource,
    MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES,
    MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, RESULT_EVENT_ENVELOPE_BYTES, validate_ceiling_names,
    validate_grant_names,
};
use serde_json::json;

fn expect_anyhow_err_contains<T: std::fmt::Debug>(res: Result<T>, needle: &str) -> Result<()> {
    match res {
        Ok(val) => bail!("expected error containing {needle:?}, got Ok({val:?})"),
        Err(err) => {
            let rendered = format!("{err:#}");
            ensure!(
                rendered.contains(needle),
                "expected error {rendered:?} to contain {needle:?}"
            );
            Ok(())
        }
    }
}

fn expect_bad_args_reason<T: std::fmt::Debug>(
    res: std::result::Result<T, CapError>,
    expected_reason: &str,
) -> Result<()> {
    match res {
        Ok(val) => bail!("expected bad_args({expected_reason:?}), got Ok({val:?})"),
        Err(err) => {
            ensure!(
                err.code() == "bad_args",
                "expected code \"bad_args\", got {:?}",
                err.code()
            );
            ensure!(
                err.reason().map(String::as_str) == Some(expected_reason),
                "expected reason {expected_reason:?}, got {:?}",
                err.reason()
            );
            Ok(())
        }
    }
}

#[test]
fn location_reading_validate_precedence_and_precision_ceiling_boundaries() -> Result<()> {
    // Inclusive corners (`lat = ±90`, `lon = ±180`, `accuracy_m = 0.0` / `-0.0`) pass.
    for (lat, lon, accuracy_m) in [
        (-90.0, -180.0, 0.0),
        (90.0, 180.0, -0.0),
        (0.0, 0.0, 12.5),
    ] {
        let reading = LocationReading {
            lat,
            lon,
            accuracy_m,
            fix_age_ms: 0,
            source: LocationSource::Gnss,
        };
        reading.validate()?;
    }

    // Precedence: `lat` is checked before `lon` and `accuracy_m`.
    let all_bad = LocationReading {
        lat: f64::NAN,
        lon: 200.0,
        accuracy_m: -5.0,
        fix_age_ms: 10,
        source: LocationSource::Network,
    };
    expect_anyhow_err_contains(all_bad.validate(), "lat out of range")?;

    // Precedence: `lon` is checked before `accuracy_m`.
    let lon_and_acc_bad = LocationReading {
        lat: 45.0,
        lon: f64::INFINITY,
        accuracy_m: -1.0,
        fix_age_ms: 10,
        source: LocationSource::Ip,
    };
    expect_anyhow_err_contains(lon_and_acc_bad.validate(), "lon out of range")?;

    // Only `accuracy_m` invalid (negative or non-finite).
    for bad_acc in [-0.0001, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let acc_bad = LocationReading {
            lat: 45.0,
            lon: -90.0,
            accuracy_m: bad_acc,
            fix_age_ms: 0,
            source: LocationSource::CallerSupplied,
        };
        expect_anyhow_err_contains(acc_bad.validate(), "accuracy_m out of range")?;
    }

    // `refuse_beyond_ceiling`: exact equality passes; strictly greater refuses
    // with `CapError::precision_ceiling()` (`outside_ceiling` / `precision_ceiling`).
    let reading = LocationReading {
        lat: 44.5,
        lon: -91.2,
        accuracy_m: 25.0,
        fix_age_ms: 500,
        source: LocationSource::Gnss,
    };
    reading.refuse_beyond_ceiling(25.0).map_err(|err| {
        anyhow::anyhow!("exact precision ceiling should pass, got {err:?}")
    })?;
    match reading.refuse_beyond_ceiling(24.999) {
        Ok(()) => bail!("accuracy_m > ceiling_m must be refused"),
        Err(err) => {
            ensure!(err == CapError::precision_ceiling());
            ensure!(err.code() == "outside_ceiling");
            ensure!(err.reason().map(String::as_str) == Some("precision_ceiling"));
        }
    }

    Ok(())
}

#[test]
fn device_manifest_from_json_and_requested_version_diagnostic_order() -> Result<()> {
    // Version check precedes all 5 section checks even when every section is absent.
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({})),
        "device manifest carries no version",
    )?;
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({ "manifest": { "v": "1" } })),
        "device manifest carries no version",
    )?;
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({ "manifest": { "v": DEVICE_MANIFEST_VERSION + 1 } })),
        "unsupported device manifest version",
    )?;

    // Section checks run in deterministic order:
    // display -> input -> sensors -> audio -> network.
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({ "manifest": { "v": DEVICE_MANIFEST_VERSION } })),
        "device manifest is missing section display",
    )?;
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({
            "manifest": { "v": DEVICE_MANIFEST_VERSION },
            "display": []
        })),
        "device manifest section display is not an object",
    )?;
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({
            "manifest": { "v": DEVICE_MANIFEST_VERSION },
            "display": {}
        })),
        "device manifest is missing section input",
    )?;
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({
            "manifest": { "v": DEVICE_MANIFEST_VERSION },
            "display": {},
            "input": {},
            "sensors": "none"
        })),
        "device manifest section sensors is not an object",
    )?;
    expect_bad_args_reason(
        DeviceManifest::from_json(&json!({
            "manifest": { "v": DEVICE_MANIFEST_VERSION },
            "display": {},
            "input": {},
            "sensors": {},
            "audio": {}
        })),
        "device manifest is missing section network",
    )?;

    // `requested_version`: absent `v` defaults to `DEVICE_MANIFEST_VERSION` (1);
    // non-u64 `v` reports unsigned-integer defect; wrong u64 reports unsupported.
    let default_v = DeviceManifest::requested_version(&json!({}))
        .map_err(|err| anyhow::anyhow!("missing v should default to 1, got {err:?}"))?;
    ensure!(default_v == DEVICE_MANIFEST_VERSION);

    for bad_type in [json!(null), json!("1"), json!(-1), json!(1.0), json!(true)] {
        expect_bad_args_reason(
            DeviceManifest::requested_version(&json!({ "v": bad_type })),
            "device.info v is not an unsigned integer",
        )?;
    }
    for unsupported in [0_u64, 2_u64, u64::MAX] {
        expect_bad_args_reason(
            DeviceManifest::requested_version(&json!({ "v": unsupported })),
            "unsupported device manifest version",
        )?;
    }

    Ok(())
}

#[test]
fn ceiling_validator_precedence_and_section2_2_budget_invariants() -> Result<()> {
    // `validate_grant_names` accepts `"*"` and known names, and names the first
    // unknown capability on failure.
    validate_grant_names(&[String::from("*"), String::from("time.now")])?;
    expect_anyhow_err_contains(
        validate_grant_names(&[String::from("*"), String::from("no.such.cap")]),
        "unknown capability \"no.such.cap\"",
    )?;

    // `validate_ceiling_names` rejects `"*"` BEFORE checking unknown names,
    // even when an unknown capability precedes `"*"` in the slice.
    expect_anyhow_err_contains(
        validate_ceiling_names(&[String::from("no.such.cap"), String::from("*")]),
        "a capability ceiling lists names; `*` only grants",
    )?;
    expect_anyhow_err_contains(
        validate_ceiling_names(&[String::from("time.now"), String::from("no.such.cap")]),
        "unknown capability \"no.such.cap\"",
    )?;

    // §2.2 derived formulas and cross-limit framing invariants.
    ensure!(MAX_SCHEDULE_HORIZON_MS == MAX_SCHEDULE_HORIZON_DAYS * 86_400_000);
    ensure!(MAX_BLOB_ENCODED_BYTES == 4 * (MAX_BLOB_BYTES + 2).div_euclid(3));
    ensure!(MAX_BLOB_ENCODED_BYTES < MAX_EVENT_BYTES);
    ensure!(MAX_BLOB_BYTES * MAX_BLOBS >= MAX_BLOB_TOTAL_BYTES);
    ensure!(MAX_RECORDS_RESULT_PAGE_BYTES == MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES);
    ensure!(MAX_RECORDS_RESULT_PAGE_BYTES < MAX_RECORDS_PAGE_BYTES);
    ensure!(MAX_KV_KEY_BYTES + MAX_KV_VALUE_BYTES <= MAX_KV_TOTAL_BYTES);
    ensure!(MAX_HTTP_FETCH_RESPONSE_BYTES < MAX_EVENT_BYTES);
    ensure!(MAX_CLIENT_FILE_READ_BYTES < MAX_EVENT_BYTES);
    ensure!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES <= RESULT_EVENT_ENVELOPE_BYTES);

    Ok(())
}
