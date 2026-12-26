//! Section 3 (`Response Events and Error Codes`) wire-format and refusal-mapper
//! contract tests binding `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to
//! `id_caps::world_caps`.
//!
//! Covers Section 3 wire contracts not exercised by
//! `wants_protocol_section3_error_codes_contract.rs`:
//! - `result_event` exact `MAX_EVENT_BYTES` boundary (`<= MAX_EVENT_BYTES`
//!   preserved; `MAX_EVENT_BYTES + 1` replaced with `result_too_large` and no
//!   `"reason"` field on both `Ok` and oversized `Err` reasons),
//! - `subscription_refused_event` optional `"reason"` omission vs inclusion,
//! - `loc_watch_reading_event` wire JSON for all 4 `LocationSource` variants
//!   (`gnss`, `network`, `ip`, `caller_supplied`) and
//!   `LocationReading::refuse_beyond_ceiling` (`outside_ceiling` +
//!   `precision_ceiling`),
//! - `loc_watch_revocation_event` exact wire payload
//!   (`{"cap":"loc.watch","event":"revoked","reason":"consent_withdrawn"}`),
//! - `LocationConsent::refusal`, `SpeechCaptureConsent::refusal`, and
//!   `SpeechMicrophone::refusal` mappings to Section 3 standardized `CapError`
//!   constructors.

use id_caps::world_caps::{
    CapError, LocationConsent, LocationReading, LocationSource, MAX_EVENT_BYTES,
    SpeechCaptureConsent, SpeechMicrophone, loc_watch_reading_event, loc_watch_revocation_event,
    result_event, subscription_refused_event,
};
use serde_json::{Value, json};

#[test]
fn result_event_enforces_exact_max_event_bytes_boundary_and_strips_reason() -> Result<(), String> {
    let base_ok = result_event("r0", Ok(json!("")));
    let exact_payload = "x".repeat(MAX_EVENT_BYTES - base_ok.len());
    let exact_event = result_event("r0", Ok(json!(exact_payload)));
    assert_eq!(exact_event.len(), MAX_EVENT_BYTES);
    let exact_json: Value =
        serde_json::from_str(&exact_event).map_err(|err| format!("invalid json: {err}"))?;
    assert_eq!(exact_json["cap"], json!("result"));
    assert_eq!(exact_json["id"], json!("r0"));
    assert_eq!(exact_json["ok"], json!(true));
    assert_eq!(exact_json["value"], json!(exact_payload));

    let over_payload = "x".repeat(MAX_EVENT_BYTES - base_ok.len() + 1);
    let over_event = result_event("r0", Ok(json!(over_payload)));
    let over_json: Value =
        serde_json::from_str(&over_event).map_err(|err| format!("invalid json: {err}"))?;
    assert_eq!(
        over_json,
        json!({
            "cap": "result",
            "id": "r0",
            "ok": false,
            "error": "result_too_large"
        })
    );
    assert!(over_json.get("reason").is_none());

    // Even an Err with an oversized advisory reason falls back to result_too_large without reason.
    let huge_err = CapError::failed_with("e".repeat(MAX_EVENT_BYTES));
    let over_err_event = result_event("r1", Err(huge_err));
    let over_err_json: Value =
        serde_json::from_str(&over_err_event).map_err(|err| format!("invalid json: {err}"))?;
    assert_eq!(
        over_err_json,
        json!({
            "cap": "result",
            "id": "r1",
            "ok": false,
            "error": "result_too_large"
        })
    );
    assert!(over_err_json.get("reason").is_none());
    Ok(())
}

#[test]
fn subscription_refused_event_omits_or_includes_advisory_reason() -> Result<(), String> {
    let without_reason = subscription_refused_event("players", &CapError::denied());
    let parsed_without: Value =
        serde_json::from_str(&without_reason).map_err(|err| format!("invalid json: {err}"))?;
    assert_eq!(
        parsed_without,
        json!({
            "cap": "subscription",
            "spec": "players",
            "ok": false,
            "error": "cap_denied"
        })
    );
    assert!(parsed_without.get("reason").is_none());

    let with_reason =
        subscription_refused_event("loc.watch:5000", &CapError::consent_required());
    let parsed_with: Value =
        serde_json::from_str(&with_reason).map_err(|err| format!("invalid json: {err}"))?;
    assert_eq!(
        parsed_with,
        json!({
            "cap": "subscription",
            "spec": "loc.watch:5000",
            "ok": false,
            "error": "cap_denied",
            "reason": "consent_required"
        })
    );
    Ok(())
}

#[test]
fn loc_watch_reading_and_revocation_events_match_section3_wire_format() -> Result<(), String> {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire_source) in sources {
        let reading = LocationReading {
            lat: 44.5819,
            lon: -91.2249,
            accuracy_m: 12.5,
            fix_age_ms: 250,
            source,
        };
        assert!(reading.validate().is_ok());
        assert_eq!(reading.refuse_beyond_ceiling(12.5), Ok(()));
        assert_eq!(
            reading.refuse_beyond_ceiling(10.0),
            Err(CapError::precision_ceiling())
        );

        let raw = loc_watch_reading_event(&reading);
        let parsed: Value =
            serde_json::from_str(&raw).map_err(|err| format!("invalid reading json: {err}"))?;
        assert_eq!(
            parsed,
            json!({
                "cap": "loc.watch",
                "lat": 44.5819,
                "lon": -91.2249,
                "accuracy_m": 12.5,
                "fix_age_ms": 250,
                "source": wire_source
            })
        );
    }

    let revoked_raw = loc_watch_revocation_event();
    let revoked: Value =
        serde_json::from_str(&revoked_raw).map_err(|err| format!("invalid revocation json: {err}"))?;
    assert_eq!(
        revoked,
        json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        })
    );
    Ok(())
}

#[test]
fn sensor_consent_and_microphone_refusals_map_to_section3_standardized_errors() {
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
}
