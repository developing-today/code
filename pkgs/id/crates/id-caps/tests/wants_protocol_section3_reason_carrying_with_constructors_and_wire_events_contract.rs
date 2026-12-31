//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes):
//! - All 6 `*_with(reason)` `CapError` constructors (`unknown_with`, `bad_args_with`,
//!   `denied_with`, `outside_ceiling_with`, `failed_with`, `actor_denied_with`) preserve exact
//!   `code()` and `reason()` and emit exact 5-key wire JSON in `result_event` and
//!   `subscription_refused_event`
//! - Empty-string and JSON-escaped (`\"`, `\n`, `\\`) reasons round-trip cleanly through both
//!   wire event helpers
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{CapError, result_event, subscription_refused_event};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn all_six_with_constructors_emit_exact_five_key_wire_events() -> TestResult {
    let cases = [
        (
            CapError::unknown_with("unknown cap detail"),
            "unknown_cap",
            "unknown cap detail",
        ),
        (
            CapError::bad_args_with("missing path"),
            "bad_args",
            "missing path",
        ),
        (
            CapError::denied_with("not granted"),
            "cap_denied",
            "not granted",
        ),
        (
            CapError::outside_ceiling_with("blocked by world ceiling"),
            "outside_ceiling",
            "blocked by world ceiling",
        ),
        (
            CapError::failed_with("provider timeout"),
            "failed",
            "provider timeout",
        ),
        (
            CapError::actor_denied_with("needs CHAT scope"),
            "actor_denied",
            "needs CHAT scope",
        ),
    ];

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let res_json: serde_json::Value =
            serde_json::from_str(&result_event("req-w", Err(err.clone())))?;
        assert_eq!(
            res_json,
            serde_json::json!({
                "cap": "result",
                "id": "req-w",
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

#[test]
fn empty_and_escaped_reasons_round_trip_cleanly_in_wire_events() -> TestResult {
    for raw in ["", "quote \"here\"\nline\\two"] {
        let err = CapError::bad_args_with(raw);
        let res_json: serde_json::Value =
            serde_json::from_str(&result_event("esc-1", Err(err.clone())))?;
        assert_eq!(res_json["error"], "bad_args");
        assert_eq!(res_json["reason"], raw);

        let sub_json: serde_json::Value =
            serde_json::from_str(&subscription_refused_event("players", &err))?;
        assert_eq!(sub_json["error"], "bad_args");
        assert_eq!(sub_json["reason"], raw);
    }
    Ok(())
}
