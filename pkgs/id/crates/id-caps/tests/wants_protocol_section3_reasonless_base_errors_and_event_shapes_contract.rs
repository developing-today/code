//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes):
//! - All 7 reasonless base `CapError` constructors (`denied`, `unknown`, `bad_args`, `failed`,
//!   `actor_denied`, `outside_ceiling`, `result_too_large`) emit exact 4-key wire JSON without
//!   `"reason"` in both `result_event` and `subscription_refused_event`
//! - `result_event` success wire shape across JSON value kinds (`null`, `bool`, integer, string,
//!   array, object) without `"error"` or `"reason"`
//! - `CapLedger::grant_on_use()` accessor and `decide(cap)` delegation to `decide_for(cap, true)`
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, result_event, subscription_refused_event,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn all_seven_reasonless_base_cap_errors_omit_reason_in_result_and_subscription_events()
-> TestResult {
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
            serde_json::from_str(&result_event("req-1", Err(err.clone())))?;
        assert_eq!(
            res_json,
            serde_json::json!({
                "cap": "result",
                "id": "req-1",
                "ok": false,
                "error": expected_code,
            })
        );
        assert!(res_json.get("reason").is_none());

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
        assert!(sub_json.get("reason").is_none());
    }
    Ok(())
}

#[test]
fn result_event_success_preserves_all_json_value_kinds_without_error_keys() -> TestResult {
    let values = [
        serde_json::Value::Null,
        serde_json::json!(true),
        serde_json::json!(42),
        serde_json::json!("ok"),
        serde_json::json!([1, 2, 3]),
        serde_json::json!({"now": 1_700_000_000_000u64}),
    ];
    for value in values {
        let parsed: serde_json::Value =
            serde_json::from_str(&result_event("ok-id", Ok(value.clone())))?;
        assert_eq!(
            parsed,
            serde_json::json!({
                "cap": "result",
                "id": "ok-id",
                "ok": true,
                "value": value,
            })
        );
        assert!(parsed.get("error").is_none());
        assert!(parsed.get("reason").is_none());
    }
    Ok(())
}

#[test]
fn cap_ledger_grant_on_use_accessor_and_decide_delegation_match_spec() {
    let mut a = CapLedger::new(BTreeSet::new(), true);
    let mut b = CapLedger::new(BTreeSet::new(), true);
    assert!(a.grant_on_use());
    assert_eq!(a.decide("time.now"), Decision::AllowAndGrant);
    assert_eq!(b.decide_for("time.now", true), Decision::AllowAndGrant);
    assert_eq!(a.granted(), b.granted());

    let c = CapLedger::new(BTreeSet::new(), false);
    assert!(!c.grant_on_use());
}
