//! Contract tests for `WANTS_PROTOCOL.md` Section 3:
//! all 7 `CapErrorCode` wire values, all 6 `*_with` advisory constructors,
//! all 7 standardized advisory constructors, `result_event` exact-boundary
//! `MAX_EVENT_BYTES` fallback, and `subscription_refused_event` non-truncation.

use id_caps::world_caps::{CapError, MAX_EVENT_BYTES, result_event, subscription_refused_event};
use serde_json::{Value, json};

#[test]
fn all_seven_base_cap_error_codes_match_section3_wire_table() {
    let cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];

    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason(), None);
    }
}

#[test]
fn all_six_custom_reason_constructors_preserve_wire_code_and_reason() {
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

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
    }
}

#[test]
fn all_seven_standardized_advisory_constructors_match_section3_table() {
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
    }
}

#[test]
fn result_event_envelopes_and_exact_max_event_bytes_boundary() {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    // Success envelope
    let ok_raw = result_event("req-1", Ok(json!({"now": 1_700_000_000u64})));
    assert_eq!(
        serde_json::from_str::<Value>(&ok_raw).ok(),
        Some(
            json!({"cap": "result", "id": "req-1", "ok": true, "value": {"now": 1_700_000_000u64}})
        )
    );

    // Failure without reason omits "reason"
    let err_plain_raw = result_event("req-2", Err(CapError::denied()));
    assert_eq!(
        serde_json::from_str::<Value>(&err_plain_raw).ok(),
        Some(json!({"cap": "result", "id": "req-2", "ok": false, "error": "cap_denied"}))
    );

    // Failure with advisory reason includes "reason"
    let err_reason_raw = result_event("req-3", Err(CapError::consent_required()));
    assert_eq!(
        serde_json::from_str::<Value>(&err_reason_raw).ok(),
        Some(json!({
            "cap": "result",
            "id": "req-3",
            "ok": false,
            "error": "cap_denied",
            "reason": "consent_required"
        }))
    );

    // Exact MAX_EVENT_BYTES boundary for Ok(Value::String)
    let empty_ok_len = result_event("req-b", Ok(json!(""))).len();
    let exact_fill = "a".repeat(MAX_EVENT_BYTES - empty_ok_len);
    let exact_ok_raw = result_event("req-b", Ok(json!(exact_fill)));
    assert_eq!(exact_ok_raw.len(), MAX_EVENT_BYTES);
    assert_eq!(
        serde_json::from_str::<Value>(&exact_ok_raw)
            .ok()
            .and_then(|v| v.get("ok").and_then(Value::as_bool)),
        Some(true)
    );

    // MAX_EVENT_BYTES + 1 for Ok(value) collapses to result_too_large without "reason"
    let over_fill = "a".repeat(MAX_EVENT_BYTES - empty_ok_len + 1);
    let over_ok_raw = result_event("req-b", Ok(json!(over_fill)));
    assert_eq!(
        serde_json::from_str::<Value>(&over_ok_raw).ok(),
        Some(json!({"cap": "result", "id": "req-b", "ok": false, "error": "result_too_large"}))
    );

    // Oversized Err(error) with huge advisory reason also collapses to result_too_large without "reason"
    let huge_reason = "r".repeat(MAX_EVENT_BYTES);
    let over_err_raw = result_event("req-e", Err(CapError::failed_with(huge_reason)));
    assert_eq!(
        serde_json::from_str::<Value>(&over_err_raw).ok(),
        Some(json!({"cap": "result", "id": "req-e", "ok": false, "error": "result_too_large"}))
    );
}

#[test]
fn subscription_refused_event_shape_and_no_max_event_bytes_fallback() {
    let plain_raw = subscription_refused_event("time.tick:1000", &CapError::denied());
    assert_eq!(
        serde_json::from_str::<Value>(&plain_raw).ok(),
        Some(json!({
            "cap": "subscription",
            "spec": "time.tick:1000",
            "ok": false,
            "error": "cap_denied"
        }))
    );

    let with_reason_raw =
        subscription_refused_event("loc.watch:5000", &CapError::consent_required());
    assert_eq!(
        serde_json::from_str::<Value>(&with_reason_raw).ok(),
        Some(json!({
            "cap": "subscription",
            "spec": "loc.watch:5000",
            "ok": false,
            "error": "cap_denied",
            "reason": "consent_required"
        }))
    );

    // Unlike result_event, subscription_refused_event does not apply a MAX_EVENT_BYTES fallback.
    let huge_reason = "x".repeat(MAX_EVENT_BYTES + 128);
    let huge_raw =
        subscription_refused_event("players", &CapError::failed_with(huge_reason.clone()));
    assert!(huge_raw.len() > MAX_EVENT_BYTES);
    assert_eq!(
        serde_json::from_str::<Value>(&huge_raw).ok(),
        Some(json!({
            "cap": "subscription",
            "spec": "players",
            "ok": false,
            "error": "failed",
            "reason": huge_reason
        }))
    );
}
