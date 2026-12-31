//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (Response Events and Error Codes):
//! all 7 stable `CapErrorCode` wire codes, all 6 `*_with` and 7 standardized advisory
//! constructors on `CapError`, and the exact `MAX_EVENT_BYTES` (`65_536`) boundary
//! asymmetry between `result_event` and `subscription_refused_event`.
//!
//! Refs #31813

use id_caps::world_caps::{CapError, MAX_EVENT_BYTES, result_event, subscription_refused_event};
use serde_json::{Value, json};

#[test]
fn all_seven_base_error_constructors_omit_reason_and_emit_stable_codes()
-> Result<(), serde_json::Error> {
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

        let res_json: Value = serde_json::from_str(&result_event("req-base", Err(err.clone())))?;
        assert_eq!(
            res_json,
            json!({
                "cap": "result",
                "id": "req-base",
                "ok": false,
                "error": expected_code,
            })
        );
        assert!(res_json.get("reason").is_none());

        let sub_json: Value =
            serde_json::from_str(&subscription_refused_event("time.tick:1000", &err))?;
        assert_eq!(
            sub_json,
            json!({
                "cap": "subscription",
                "spec": "time.tick:1000",
                "ok": false,
                "error": expected_code,
            })
        );
        assert!(sub_json.get("reason").is_none());
    }

    Ok(())
}

#[test]
fn custom_with_and_standardized_advisory_constructors_match_section3_table()
-> Result<(), serde_json::Error> {
    let with_cases = [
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

    for (err, expected_code, expected_reason) in with_cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
    }

    let std_cases = [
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

    for (err, expected_code, expected_reason) in std_cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let res_json: Value = serde_json::from_str(&result_event("req-std", Err(err)))?;
        assert_eq!(
            res_json,
            json!({
                "cap": "result",
                "id": "req-std",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );
    }

    Ok(())
}

#[test]
fn max_event_bytes_boundary_and_subscription_refusal_asymmetry() -> Result<(), serde_json::Error> {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    // Measure empty-string Ok payload overhead to hit exact MAX_EVENT_BYTES and MAX_EVENT_BYTES + 1.
    let probe = result_event("b", Ok(json!("")));
    let overhead = probe.len();
    assert!(overhead < MAX_EVENT_BYTES);

    let exact_payload = "a".repeat(MAX_EVENT_BYTES - overhead);
    let at_limit = result_event("b", Ok(json!(exact_payload)));
    assert_eq!(at_limit.len(), MAX_EVENT_BYTES);
    let at_limit_json: Value = serde_json::from_str(&at_limit)?;
    assert_eq!(at_limit_json["ok"], json!(true));

    let over_payload = "a".repeat(MAX_EVENT_BYTES - overhead + 1);
    let over_limit = result_event("b", Ok(json!(over_payload)));
    let over_limit_json: Value = serde_json::from_str(&over_limit)?;
    assert_eq!(
        over_limit_json,
        json!({
            "cap": "result",
            "id": "b",
            "ok": false,
            "error": "result_too_large",
        })
    );
    assert!(over_limit_json.get("reason").is_none());

    // Oversized Err reason on result_event collapses to result_too_large without reason.
    let huge_reason = "r".repeat(MAX_EVENT_BYTES);
    let huge_err = CapError::failed_with(huge_reason.clone());
    let collapsed = result_event("err-huge", Err(huge_err.clone()));
    let collapsed_json: Value = serde_json::from_str(&collapsed)?;
    assert_eq!(
        collapsed_json,
        json!({
            "cap": "result",
            "id": "err-huge",
            "ok": false,
            "error": "result_too_large",
        })
    );
    assert!(collapsed_json.get("reason").is_none());

    // Unlike result_event, subscription_refused_event does NOT apply a MAX_EVENT_BYTES fallback.
    let sub_raw = subscription_refused_event("loc.watch:1000", &huge_err);
    assert!(sub_raw.len() > MAX_EVENT_BYTES);
    let sub_json: Value = serde_json::from_str(&sub_raw)?;
    assert_eq!(sub_json["cap"], json!("subscription"));
    assert_eq!(sub_json["spec"], json!("loc.watch:1000"));
    assert_eq!(sub_json["ok"], json!(false));
    assert_eq!(sub_json["error"], json!("failed"));
    assert_eq!(sub_json["reason"], json!(huge_reason));

    Ok(())
}
