//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`## 3. Response Events and Error Codes`):
//! - All 7 standardized `CapError` advisory `"reason"` constructors plus
//!   `CapError::actor_denied_with("restarted")` across `result_event` and
//!   `subscription_refused_event`, and omission of `"reason"` on plain error codes.
//! - Exact 7-step decision precedence of `CapLedger::decide_for(cap, actor_permits)`
//!   including `UNKNOWN_CAP_USAGE_KEY` aggregation and sensor-cap consent protection.
//! - Oversized `result_event` replacement with `error: "result_too_large"`.

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY, result_event,
    subscription_refused_event,
};
use serde_json::{Value, json};

#[test]
fn section_3_standardized_cap_error_constructors_serialize_exact_wire_code_and_reason()
-> Result<(), Box<dyn Error>> {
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
        (
            CapError::actor_denied_with("restarted"),
            "actor_denied",
            "restarted",
        ),
    ];

    for (err, expected_code, expected_reason) in cases {
        let res_wire = result_event("req-1", Err(err.clone()));
        let res_json: Value = serde_json::from_str(&res_wire)?;
        assert_eq!(res_json["cap"], "result");
        assert_eq!(res_json["id"], "req-1");
        assert_eq!(res_json["ok"], false);
        assert_eq!(res_json["error"], expected_code);
        assert_eq!(res_json["reason"], expected_reason);

        let sub_wire = subscription_refused_event("loc.watch:5000", &err);
        let sub_json: Value = serde_json::from_str(&sub_wire)?;
        assert_eq!(sub_json["cap"], "subscription");
        assert_eq!(sub_json["spec"], "loc.watch:5000");
        assert_eq!(sub_json["ok"], false);
        assert_eq!(sub_json["error"], expected_code);
        assert_eq!(sub_json["reason"], expected_reason);
    }

    // All 7 plain CapError constructors serialize without an advisory "reason" field.
    let plain_cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    for (err, expected_code) in plain_cases {
        let wire = result_event("plain", Err(err));
        let parsed: Value = serde_json::from_str(&wire)?;
        assert_eq!(parsed["ok"], false);
        assert_eq!(parsed["error"], expected_code);
        assert!(parsed.get("reason").is_none());
    }
    Ok(())
}

#[test]
fn section_3_cap_ledger_decide_for_enforces_exact_seven_step_precedence() {
    let mut granted = BTreeSet::new();
    granted.insert("*".to_owned());
    granted.insert("http.fetch".to_owned());

    let mut ledger = CapLedger::new(granted, true);
    let mut allowed = BTreeSet::new();
    allowed.insert("chat.say".to_owned());
    allowed.insert("loc.position".to_owned());
    allowed.insert("speech.capture".to_owned());
    ledger.set_allowed(allowed);

    // Step 1: unknown beats ceiling & actor_permits=false, aggregates under UNKNOWN_CAP_USAGE_KEY.
    assert_eq!(
        ledger.decide_for("no.such.cap", false),
        Decision::Deny(CapError::unknown())
    );
    assert!(ledger.usage().contains_key(UNKNOWN_CAP_USAGE_KEY));
    assert!(!ledger.usage().contains_key("no.such.cap"));

    // Step 2: outside ceiling beats actor_permits=false and explicit grant ("http.fetch").
    assert_eq!(
        ledger.decide_for("http.fetch", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // Step 3: !actor_permits beats wildcard grant on allowed cap ("chat.say").
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );

    // Step 4: wildcard "*" allows non-sensor cap ("chat.say").
    assert_eq!(ledger.decide_for("chat.say", true), Decision::Allow);

    // Step 5: ungranted sensor caps refuse with consent_required even with "*" & grant_on_use=true.
    assert_eq!(
        ledger.decide_for("loc.position", true),
        Decision::Deny(CapError::consent_required())
    );
    assert_eq!(
        ledger.decide_for("speech.capture", true),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.position"));
    assert!(!ledger.granted().contains("speech.capture"));

    // Step 6: grant_on_use=true on ungranted non-sensor cap yields AllowAndGrant then Allow.
    let mut gou_ledger = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(
        gou_ledger.decide_for("chat.say", true),
        Decision::AllowAndGrant
    );
    assert!(gou_ledger.granted().contains("chat.say"));
    assert_eq!(gou_ledger.decide_for("chat.say", true), Decision::Allow);

    // Step 7: grant_on_use=false on ungranted non-sensor cap yields Deny(CapError::denied()).
    let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(
        strict_ledger.decide_for("chat.say", true),
        Decision::Deny(CapError::denied())
    );
}

#[test]
fn section_3_result_event_replaces_oversized_payload_with_result_too_large()
-> Result<(), Box<dyn Error>> {
    let oversized = json!({ "blob": "x".repeat(MAX_EVENT_BYTES) });
    let wire = result_event("oversized-id", Ok(oversized));
    let parsed: Value = serde_json::from_str(&wire)?;
    assert_eq!(parsed["cap"], "result");
    assert_eq!(parsed["id"], "oversized-id");
    assert_eq!(parsed["ok"], false);
    assert_eq!(parsed["error"], "result_too_large");
    assert!(parsed.get("reason").is_none());
    assert!(wire.len() <= MAX_EVENT_BYTES);
    Ok(())
}
