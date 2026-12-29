//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (Response Events and Error
//! Codes):
//! - All 7 stable `CapErrorCode` wire values (`cap_denied`, `unknown_cap`,
//!   `bad_args`, `failed`, `actor_denied`, `outside_ceiling`,
//!   `result_too_large`).
//! - All 7 standardized advisory `"reason"` constructors on `CapError`.
//! - `result_event` success, failure (with/without `"reason"`), and
//!   `MAX_EVENT_BYTES` (`65536`) oversized fallback omitting `"reason"`.
//! - `subscription_refused_event` wire format (including no `MAX_EVENT_BYTES`
//!   truncation fallback).

use id_caps::world_caps::{
    CapError, MAX_EVENT_BYTES, result_event, subscription_refused_event,
};

#[test]
fn all_seven_cap_error_wire_codes_and_advisory_constructors_match_spec() {
    let base_cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];

    for (err, expected_code) in base_cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason(), None);
    }

    let advisory_cases = [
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

    for (err, expected_code, expected_reason) in advisory_cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason(), Some(expected_reason));
    }
}

#[test]
fn result_event_formats_success_failure_and_oversized_fallback() {
    let ok_raw = result_event("r1", Ok(serde_json::json!({"sent": true})));
    let ok_val: Result<serde_json::Value, _> = serde_json::from_str(&ok_raw);
    assert!(ok_val.is_ok());
    if let Ok(v) = ok_val {
        assert_eq!(v["cap"], "result");
        assert_eq!(v["id"], "r1");
        assert_eq!(v["ok"], true);
        assert_eq!(v["value"], serde_json::json!({"sent": true}));
    }

    let err_no_reason = result_event("r2", Err(CapError::denied()));
    let err_val: Result<serde_json::Value, _> = serde_json::from_str(&err_no_reason);
    assert!(err_val.is_ok());
    if let Ok(v) = err_val {
        assert_eq!(v["cap"], "result");
        assert_eq!(v["id"], "r2");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "cap_denied");
        assert!(v.get("reason").is_none());
    }

    let err_with_reason = result_event("r3", Err(CapError::actor_denied_with("restarted")));
    let reason_val: Result<serde_json::Value, _> = serde_json::from_str(&err_with_reason);
    assert!(reason_val.is_ok());
    if let Ok(v) = reason_val {
        assert_eq!(v["cap"], "result");
        assert_eq!(v["id"], "r3");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "actor_denied");
        assert_eq!(v["reason"], "restarted");
    }

    // Oversized Ok(value) and oversized Err(reason) both collapse to result_too_large without reason.
    let huge = "x".repeat(MAX_EVENT_BYTES + 64);
    for raw in [
        result_event("r4", Ok(serde_json::Value::String(huge.clone()))),
        result_event("r4", Err(CapError::failed_with(huge))),
    ] {
        assert!(raw.len() <= MAX_EVENT_BYTES);
        let parsed: Result<serde_json::Value, _> = serde_json::from_str(&raw);
        assert!(parsed.is_ok());
        if let Ok(v) = parsed {
            assert_eq!(v["cap"], "result");
            assert_eq!(v["id"], "r4");
            assert_eq!(v["ok"], false);
            assert_eq!(v["error"], "result_too_large");
            assert!(v.get("reason").is_none());
        }
    }
}

#[test]
fn subscription_refused_event_formats_wire_json_without_max_event_bytes_fallback() {
    let basic = subscription_refused_event("players", &CapError::denied());
    let basic_val: Result<serde_json::Value, _> = serde_json::from_str(&basic);
    assert!(basic_val.is_ok());
    if let Ok(v) = basic_val {
        assert_eq!(v["cap"], "subscription");
        assert_eq!(v["spec"], "players");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "cap_denied");
        assert!(v.get("reason").is_none());
    }

    let huge_reason = "r".repeat(MAX_EVENT_BYTES + 32);
    let large = subscription_refused_event("loc.watch:5000", &CapError::bad_args_with(huge_reason));
    assert!(large.len() > MAX_EVENT_BYTES);
    let large_val: Result<serde_json::Value, _> = serde_json::from_str(&large);
    assert!(large_val.is_ok());
    if let Ok(v) = large_val {
        assert_eq!(v["cap"], "subscription");
        assert_eq!(v["spec"], "loc.watch:5000");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "bad_args");
        assert!(v.get("reason").is_some());
    }
}
