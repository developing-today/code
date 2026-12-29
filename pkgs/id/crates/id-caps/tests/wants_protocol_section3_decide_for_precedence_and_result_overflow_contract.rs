//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`## 3. Response Events and Error Codes`):
//! `CapLedger::decide_for` 7-step precedence and usage accounting, plus `result_event`
//! `MAX_EVENT_BYTES` overflow replacement and `subscription_refused_event` wire shapes.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY, catalog_names,
    is_sensor_cap, result_event, subscription_refused_event,
};

#[test]
fn decide_for_precedence_unknown_beats_ceiling_actor_and_grant() {
    let mut granted = BTreeSet::new();
    granted.insert("*".to_owned());
    let mut ledger = CapLedger::new(granted, true);
    ledger.set_allowed(BTreeSet::new());

    let decision = ledger.decide_for("nonexistent.cap.one", false);
    assert_eq!(decision, Decision::Deny(CapError::unknown()));

    let decision_two = ledger.decide_for("nonexistent.cap.two", true);
    assert_eq!(decision_two, Decision::Deny(CapError::unknown()));

    let usage = ledger.usage().get(UNKNOWN_CAP_USAGE_KEY);
    assert_eq!(usage.map(|u| (u.allowed, u.denied)), Some((0, 2)));
    assert!(!ledger.usage().contains_key("nonexistent.cap.one"));
    assert!(!ledger.usage().contains_key("nonexistent.cap.two"));
}

#[test]
fn decide_for_precedence_ceiling_beats_actor_wildcard_and_grant_on_use() {
    let mut granted = BTreeSet::new();
    granted.insert("*".to_owned());
    granted.insert("chat.say".to_owned());
    let mut ledger = CapLedger::new(granted, true);
    ledger.set_allowed(BTreeSet::new());

    let decision = ledger.decide_for("chat.say", false);
    assert_eq!(decision, Decision::Deny(CapError::outside_ceiling()));
    assert_eq!(
        ledger
            .usage()
            .get("chat.say")
            .map(|u| (u.allowed, u.denied)),
        Some((0, 1))
    );
}

#[test]
fn decide_for_precedence_actor_denied_beats_explicit_grant_and_grant_on_use() {
    let mut granted = BTreeSet::new();
    granted.insert("chat.say".to_owned());
    let mut ledger = CapLedger::new(granted, true);
    ledger.set_allowed(catalog_names());

    let decision = ledger.decide_for("chat.say", false);
    assert_eq!(decision, Decision::Deny(CapError::actor_denied()));

    let ungranted_decision = ledger.decide_for("kv.get", false);
    assert_eq!(ungranted_decision, Decision::Deny(CapError::actor_denied()));
    assert!(!ledger.granted().contains("kv.get"));
}

#[test]
fn decide_for_precedence_sensor_consent_and_grant_on_use_split() {
    assert!(is_sensor_cap("loc.position"));
    assert!(!is_sensor_cap("chat.say"));

    let mut wildcard = BTreeSet::new();
    wildcard.insert("*".to_owned());
    let mut ledger = CapLedger::new(wildcard, true);
    ledger.set_allowed(catalog_names());

    assert_eq!(ledger.decide_for("chat.say", true), Decision::Allow);

    let sensor_decision = ledger.decide_for("loc.position", true);
    assert_eq!(
        sensor_decision,
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.position"));

    let mut empty_grant_on_use = CapLedger::new(BTreeSet::new(), true);
    empty_grant_on_use.set_allowed(catalog_names());
    assert_eq!(
        empty_grant_on_use.decide_for("chat.say", true),
        Decision::AllowAndGrant
    );
    assert!(empty_grant_on_use.granted().contains("chat.say"));
    assert_eq!(
        empty_grant_on_use.decide_for("chat.say", true),
        Decision::Allow
    );

    let mut strict = CapLedger::new(BTreeSet::new(), false);
    strict.set_allowed(catalog_names());
    assert_eq!(
        strict.decide_for("chat.say", true),
        Decision::Deny(CapError::denied())
    );
}

#[test]
fn result_event_overflow_replaces_oversized_payload_with_result_too_large() {
    let ok_json = result_event("req-1", Ok(serde_json::json!({"n": 1})));
    let parsed_ok = serde_json::from_str::<serde_json::Value>(&ok_json);
    assert!(parsed_ok.is_ok());
    if let Ok(val) = parsed_ok {
        assert_eq!(val["cap"], "result");
        assert_eq!(val["id"], "req-1");
        assert_eq!(val["ok"], true);
        assert_eq!(val["value"]["n"], 1);
    }

    let oversized = "x".repeat(MAX_EVENT_BYTES);
    let overflow_json = result_event("req-big", Ok(serde_json::json!(oversized)));
    assert!(overflow_json.len() <= MAX_EVENT_BYTES);
    let parsed_overflow = serde_json::from_str::<serde_json::Value>(&overflow_json);
    assert!(parsed_overflow.is_ok());
    if let Ok(val) = parsed_overflow {
        assert_eq!(val["cap"], "result");
        assert_eq!(val["id"], "req-big");
        assert_eq!(val["ok"], false);
        assert_eq!(val["error"], "result_too_large");
        assert!(val.get("reason").is_none());
    }

    let refused_json = subscription_refused_event("loc.watch:5000", &CapError::consent_required());
    let parsed_refused = serde_json::from_str::<serde_json::Value>(&refused_json);
    assert!(parsed_refused.is_ok());
    if let Ok(val) = parsed_refused {
        assert_eq!(val["cap"], "subscription");
        assert_eq!(val["spec"], "loc.watch:5000");
        assert_eq!(val["ok"], false);
        assert_eq!(val["error"], "cap_denied");
        assert_eq!(val["reason"], "consent_required");
    }
}
