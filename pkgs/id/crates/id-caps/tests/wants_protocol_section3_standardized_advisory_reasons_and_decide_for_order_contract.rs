//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (Response Events and Error Codes):
//! all 7 standardized `CapError` advisory `"reason"` constructors across `result_event`
//! and `subscription_refused_event`, the 7-step `CapLedger::decide_for` precedence order,
//! `CapLedger::set_allowed` filtering of unknown names including `"*"`, and unknown-cap
//! usage aggregation under `UNKNOWN_CAP_USAGE_KEY`.
//!
//! Refs #31813

use id_caps::world_caps::{
    CapError, CapLedger, Decision, UNKNOWN_CAP_USAGE_KEY, result_event, subscription_refused_event,
};
use serde_json::Value;
use std::collections::BTreeSet;

fn parse_obj(raw: &str) -> Result<serde_json::Map<String, Value>, String> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|err| format!("expected valid JSON event, got error: {err}"))?;
    match val {
        Value::Object(map) => Ok(map),
        other => Err(format!("expected JSON object, got: {other}")),
    }
}

#[test]
fn all_seven_standardized_cap_error_advisory_reasons_emit_exact_wire_events() -> Result<(), String>
{
    let cases: [(CapError, &str, &str); 7] = [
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

        let sub_raw = subscription_refused_event("loc.watch:5000", &err);
        let sub_obj = parse_obj(&sub_raw)?;
        assert_eq!(
            sub_obj.get("cap").and_then(Value::as_str),
            Some("subscription")
        );
        assert_eq!(
            sub_obj.get("spec").and_then(Value::as_str),
            Some("loc.watch:5000")
        );
        assert_eq!(sub_obj.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            sub_obj.get("error").and_then(Value::as_str),
            Some(expected_code)
        );
        assert_eq!(
            sub_obj.get("reason").and_then(Value::as_str),
            Some(expected_reason)
        );

        let res_raw = result_event("req-std", Err(err));
        let res_obj = parse_obj(&res_raw)?;
        assert_eq!(res_obj.get("cap").and_then(Value::as_str), Some("result"));
        assert_eq!(res_obj.get("id").and_then(Value::as_str), Some("req-std"));
        assert_eq!(res_obj.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            res_obj.get("error").and_then(Value::as_str),
            Some(expected_code)
        );
        assert_eq!(
            res_obj.get("reason").and_then(Value::as_str),
            Some(expected_reason)
        );
    }
    Ok(())
}

#[test]
fn decide_for_enforces_exact_seven_step_precedence_order() {
    // Step 1: unknown cap beats outside ceiling, !actor_permits, wildcard, and grant_on_use.
    let mut granted = BTreeSet::new();
    granted.insert(String::from("*"));
    let mut ledger = CapLedger::new(granted, true);
    ledger.set_allowed(BTreeSet::new());
    assert_eq!(
        ledger.decide_for("not.a.real.cap", false),
        Decision::Deny(CapError::unknown())
    );

    // Step 2: outside ceiling beats !actor_permits and explicit grant.
    let mut granted2 = BTreeSet::new();
    granted2.insert(String::from("chat.say"));
    let mut ledger2 = CapLedger::new(granted2, true);
    ledger2.set_allowed(BTreeSet::new());
    assert_eq!(
        ledger2.decide_for("chat.say", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // Step 3: !actor_permits beats explicit grant and wildcard.
    let mut allowed3 = BTreeSet::new();
    allowed3.insert(String::from("chat.say"));
    ledger2.set_allowed(allowed3);
    assert_eq!(
        ledger2.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );

    // Step 4: explicit grant returns Allow.
    assert_eq!(ledger2.decide_for("chat.say", true), Decision::Allow);

    // Step 5: ungranted sensor cap returns consent_required even with wildcard + grant_on_use.
    let mut wildcard_grant = BTreeSet::new();
    wildcard_grant.insert(String::from("*"));
    let mut sensor_ledger = CapLedger::new(wildcard_grant, true);
    let mut sensor_allowed = BTreeSet::new();
    sensor_allowed.insert(String::from("loc.position"));
    sensor_allowed.insert(String::from("time.now"));
    sensor_ledger.set_allowed(sensor_allowed);
    assert_eq!(
        sensor_ledger.decide_for("loc.position", true),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!sensor_ledger.granted().contains("loc.position"));
    // Wildcard still allows non-sensor cap.
    assert_eq!(sensor_ledger.decide_for("time.now", true), Decision::Allow);

    // Step 6: grant_on_use == true returns AllowAndGrant and durably inserts cap.
    let mut gou_ledger = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(
        gou_ledger.decide_for("time.now", true),
        Decision::AllowAndGrant
    );
    assert!(gou_ledger.granted().contains("time.now"));
    assert_eq!(gou_ledger.decide_for("time.now", true), Decision::Allow);

    // Step 7: otherwise Deny(CapError::denied()).
    let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(
        strict_ledger.decide_for("time.now", true),
        Decision::Deny(CapError::denied())
    );
}

#[test]
fn set_allowed_drops_unknown_names_including_wildcard_and_preserves_known_caps() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    let mut raw_allowed = BTreeSet::new();
    raw_allowed.insert(String::from("*"));
    raw_allowed.insert(String::from("bogus.cap"));
    raw_allowed.insert(String::from("time.now"));
    raw_allowed.insert(String::from("client.notify"));
    ledger.set_allowed(raw_allowed);

    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("bogus.cap"));
    assert!(ledger.allowed().contains("time.now"));
    assert!(ledger.allowed().contains("client.notify"));
    assert_eq!(ledger.allowed().len(), 2);
}

#[test]
fn decide_delegates_to_decide_for_and_aggregates_unknown_usage_bucket() {
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");

    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(
        ledger.decide("unknown.one"),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide("unknown.two"),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("unknown.three", false),
        Decision::Deny(CapError::unknown())
    );

    assert!(ledger.usage().get("unknown.one").is_none());
    assert!(ledger.usage().get("unknown.two").is_none());
    let bucket = ledger.usage().get(UNKNOWN_CAP_USAGE_KEY);
    assert!(bucket.is_some());
    if let Some(u) = bucket {
        assert_eq!(u.allowed, 0);
        assert_eq!(u.denied, 3);
    }
}
