//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`Response Events and Error Codes`):
//! exact `MAX_EVENT_BYTES` boundary in `result_event` vs. `subscription_refused_event`,
//! sensor consent/affordance refusal enums, and standardized advisory error constructors.

use anyhow::Result;
use id_caps::world_caps::{
    CapError, LocationConsent, MAX_EVENT_BYTES, SpeechCaptureConsent, SpeechMicrophone,
    result_event, subscription_refused_event,
};
use serde_json::{Value, json};

#[test]
fn result_event_exact_max_event_bytes_boundary_and_subscription_asymmetry() -> Result<()> {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    // Measure empty success envelope to construct exact MAX_EVENT_BYTES and MAX_EVENT_BYTES + 1 payloads.
    let empty_ok = result_event("b1", Ok(json!("")));
    let exact_pad = MAX_EVENT_BYTES - empty_ok.len();

    let ok_exact = result_event("b1", Ok(json!("a".repeat(exact_pad))));
    assert_eq!(ok_exact.len(), MAX_EVENT_BYTES);
    let ok_exact_json: Value = serde_json::from_str(&ok_exact)?;
    assert_eq!(ok_exact_json["cap"], "result");
    assert_eq!(ok_exact_json["id"], "b1");
    assert_eq!(ok_exact_json["ok"], true);

    let ok_over = result_event("b1", Ok(json!("a".repeat(exact_pad + 1))));
    let ok_over_json: Value = serde_json::from_str(&ok_over)?;
    assert_eq!(
        ok_over_json,
        json!({"cap": "result", "id": "b1", "ok": false, "error": "result_too_large"})
    );
    assert!(ok_over_json.get("reason").is_none());

    // Measure empty error+reason envelope to test exact boundary on Err(CapError) with large reason.
    let empty_err = result_event("b2", Err(CapError::failed_with("")));
    let exact_err_pad = MAX_EVENT_BYTES - empty_err.len();

    let err_exact = result_event("b2", Err(CapError::failed_with("x".repeat(exact_err_pad))));
    assert_eq!(err_exact.len(), MAX_EVENT_BYTES);
    let err_exact_json: Value = serde_json::from_str(&err_exact)?;
    assert_eq!(err_exact_json["ok"], false);
    assert_eq!(err_exact_json["error"], "failed");
    assert!(err_exact_json["reason"].is_string());

    let err_over = result_event(
        "b2",
        Err(CapError::failed_with("x".repeat(exact_err_pad + 1))),
    );
    let err_over_json: Value = serde_json::from_str(&err_over)?;
    assert_eq!(
        err_over_json,
        json!({"cap": "result", "id": "b2", "ok": false, "error": "result_too_large"})
    );
    assert!(err_over_json.get("reason").is_none());

    // subscription_refused_event does not apply the MAX_EVENT_BYTES fallback.
    let oversized_reason = "r".repeat(MAX_EVENT_BYTES + 128);
    let sub_raw = subscription_refused_event(
        "loc.watch:5000",
        &CapError::denied_with(oversized_reason.clone()),
    );
    assert!(sub_raw.len() > MAX_EVENT_BYTES);
    let sub_json: Value = serde_json::from_str(&sub_raw)?;
    assert_eq!(sub_json["cap"], "subscription");
    assert_eq!(sub_json["spec"], "loc.watch:5000");
    assert_eq!(sub_json["ok"], false);
    assert_eq!(sub_json["error"], "cap_denied");
    assert_eq!(sub_json["reason"], oversized_reason);
    Ok(())
}

#[test]
fn sensor_consent_and_microphone_enums_map_to_stable_refusals() {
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

#[test]
fn standardized_advisory_and_custom_with_constructors_emit_documented_codes_and_reasons()
-> Result<()> {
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
    for (err, code, reason) in standardized {
        assert_eq!(err.code(), code);
        assert_eq!(err.reason().map(String::as_str), Some(reason));
        let raw = result_event("std", Err(err));
        let parsed: Value = serde_json::from_str(&raw)?;
        assert_eq!(parsed["error"], code);
        assert_eq!(parsed["reason"], reason);
    }

    let custom_with = [
        (CapError::denied_with("d"), "cap_denied", "d"),
        (CapError::unknown_with("u"), "unknown_cap", "u"),
        (CapError::bad_args_with("b"), "bad_args", "b"),
        (CapError::failed_with("f"), "failed", "f"),
        (
            CapError::actor_denied_with("restarted"),
            "actor_denied",
            "restarted",
        ),
        (CapError::outside_ceiling_with("c"), "outside_ceiling", "c"),
    ];
    for (err, code, reason) in custom_with {
        assert_eq!(err.code(), code);
        assert_eq!(err.reason().map(String::as_str), Some(reason));
    }
    Ok(())
}
