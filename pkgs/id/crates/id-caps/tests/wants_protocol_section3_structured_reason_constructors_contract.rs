//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes — structured
//! reason constructors):
//! - All 7 structured-reason `CapError` constructors (`device_lacks_affordance`,
//!   `asr_unavailable`, `consent_required`, `isolation_boundary_violation`,
//!   `os_permission_denied`, `precision_ceiling`, `no_fix`) map to their exact canonical wire
//!   `code()` and `reason()` tokens
//! - Each constructor serializes as an exact 5-key JSON object in both `result_event` and
//!   `subscription_refused_event`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{CapError, result_event, subscription_refused_event};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn all_seven_structured_reason_constructors_match_wire_codes_and_events() -> TestResult {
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

        let res_json: serde_json::Value =
            serde_json::from_str(&result_event("sr-1", Err(err.clone())))?;
        assert_eq!(
            res_json,
            serde_json::json!({
                "cap": "result",
                "id": "sr-1",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );

        let sub_json: serde_json::Value =
            serde_json::from_str(&subscription_refused_event("loc.watch:5000", &err))?;
        assert_eq!(
            sub_json,
            serde_json::json!({
                "cap": "subscription",
                "spec": "loc.watch:5000",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );
    }
    Ok(())
}
