//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes — plain vs
//! reasoned `CapError` wire serialization):
//! - All 7 plain `CapError` constructors (`denied`, `unknown`, `bad_args`, `failed`,
//!   `actor_denied`, `outside_ceiling`, `result_too_large`) have `reason() == None` and omit
//!   `"reason"` in both `result_event` and `subscription_refused_event` (exact 4-key JSON)
//! - All 6 `*_with(reason)` constructors (`denied_with`, `unknown_with`, `bad_args_with`,
//!   `failed_with`, `actor_denied_with`, `outside_ceiling_with`) preserve `reason()` and emit
//!   exact 5-key JSON with `"reason"`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{CapError, result_event, subscription_refused_event};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn plain_cap_error_constructors_omit_reason_and_emit_four_key_wire_json() -> TestResult {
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

        let res_json: serde_json::Value =
            serde_json::from_str(&result_event("plain-1", Err(err.clone())))?;
        assert_eq!(
            res_json,
            serde_json::json!({
                "cap": "result",
                "id": "plain-1",
                "ok": false,
                "error": expected_code,
            })
        );

        let sub_json: serde_json::Value =
            serde_json::from_str(&subscription_refused_event("players", &err))?;
        assert_eq!(
            sub_json,
            serde_json::json!({
                "cap": "subscription",
                "spec": "players",
                "ok": false,
                "error": expected_code,
            })
        );
    }
    Ok(())
}

#[test]
fn reasoned_cap_error_constructors_include_reason_and_emit_five_key_wire_json() -> TestResult {
    let cases = [
        (CapError::denied_with("r_denied"), "cap_denied", "r_denied"),
        (
            CapError::unknown_with("r_unknown"),
            "unknown_cap",
            "r_unknown",
        ),
        (CapError::bad_args_with("r_args"), "bad_args", "r_args"),
        (CapError::failed_with("r_failed"), "failed", "r_failed"),
        (
            CapError::actor_denied_with("r_actor"),
            "actor_denied",
            "r_actor",
        ),
        (
            CapError::outside_ceiling_with("r_ceiling"),
            "outside_ceiling",
            "r_ceiling",
        ),
    ];

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let res_json: serde_json::Value =
            serde_json::from_str(&result_event("reason-1", Err(err.clone())))?;
        assert_eq!(
            res_json,
            serde_json::json!({
                "cap": "result",
                "id": "reason-1",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );

        let sub_json: serde_json::Value =
            serde_json::from_str(&subscription_refused_event("time.tick:500", &err))?;
        assert_eq!(
            sub_json,
            serde_json::json!({
                "cap": "subscription",
                "spec": "time.tick:500",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );
    }
    Ok(())
}
