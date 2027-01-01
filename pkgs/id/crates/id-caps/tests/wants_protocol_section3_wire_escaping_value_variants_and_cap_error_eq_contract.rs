//! Contract tests pinning `WANTS_PROTOCOL.md` §3 JSON wire escaping, multi-byte
//! UTF-8 preservation across `result_event` / `subscription_refused_event`
//! (including `result_too_large` overflow fallback), all `serde_json::Value`
//! success shapes, `CapError` equality semantics, and `CapLedger::decide_for`
//! mixed-actor usage accumulation.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_EVENT_BYTES, result_event, subscription_refused_event,
};
use serde_json::{Map, Value, json};

fn parse_object(raw: &str, context: &str) -> Result<Map<String, Value>, String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|err| format!("{context}: invalid JSON: {err}"))?;
    match parsed {
        Value::Object(map) => Ok(map),
        other => Err(format!("{context}: expected JSON object, got {other}")),
    }
}

#[test]
fn section3_result_and_subscription_events_preserve_json_escaping_and_utf8() -> Result<(), String> {
    let tricky_id = "req-\"quote\"\\slash\nline\t\u{0007}-日本語";
    let tricky_spec = "loc.watch:\"fine\"\\path\n日本語";
    let tricky_reason = "denied: \"quoted\" \\detail\nline2\t日本語";

    let ok_raw = result_event(tricky_id, Ok(json!({"msg": tricky_reason})));
    let ok_obj = parse_object(&ok_raw, "result_event Ok escaping")?;
    assert_eq!(ok_obj.len(), 4);
    assert_eq!(ok_obj.get("cap"), Some(&json!("result")));
    assert_eq!(ok_obj.get("id"), Some(&json!(tricky_id)));
    assert_eq!(ok_obj.get("ok"), Some(&json!(true)));
    assert_eq!(ok_obj.get("value"), Some(&json!({"msg": tricky_reason})));

    let err_raw = result_event(tricky_id, Err(CapError::bad_args_with(tricky_reason)));
    let err_obj = parse_object(&err_raw, "result_event Err escaping")?;
    assert_eq!(err_obj.len(), 5);
    assert_eq!(err_obj.get("cap"), Some(&json!("result")));
    assert_eq!(err_obj.get("id"), Some(&json!(tricky_id)));
    assert_eq!(err_obj.get("ok"), Some(&json!(false)));
    assert_eq!(err_obj.get("error"), Some(&json!("bad_args")));
    assert_eq!(err_obj.get("reason"), Some(&json!(tricky_reason)));

    let sub_raw =
        subscription_refused_event(tricky_spec, &CapError::actor_denied_with(tricky_reason));
    let sub_obj = parse_object(&sub_raw, "subscription_refused_event escaping")?;
    assert_eq!(sub_obj.len(), 5);
    assert_eq!(sub_obj.get("cap"), Some(&json!("subscription")));
    assert_eq!(sub_obj.get("spec"), Some(&json!(tricky_spec)));
    assert_eq!(sub_obj.get("ok"), Some(&json!(false)));
    assert_eq!(sub_obj.get("error"), Some(&json!("actor_denied")));
    assert_eq!(sub_obj.get("reason"), Some(&json!(tricky_reason)));

    // Overflow fallback must preserve the escaped `id` while stripping `reason` and `value`.
    let oversized_value = "あ".repeat((MAX_EVENT_BYTES / 3) + 16);
    let overflow_raw = result_event(tricky_id, Ok(json!(oversized_value)));
    assert!(overflow_raw.len() <= MAX_EVENT_BYTES);
    let overflow_obj = parse_object(&overflow_raw, "result_event overflow escaping")?;
    assert_eq!(overflow_obj.len(), 4);
    assert_eq!(overflow_obj.get("cap"), Some(&json!("result")));
    assert_eq!(overflow_obj.get("id"), Some(&json!(tricky_id)));
    assert_eq!(overflow_obj.get("ok"), Some(&json!(false)));
    assert_eq!(overflow_obj.get("error"), Some(&json!("result_too_large")));
    assert!(!overflow_obj.contains_key("reason"));
    assert!(!overflow_obj.contains_key("value"));

    Ok(())
}

#[test]
fn section3_result_event_ok_preserves_all_six_json_value_variants() -> Result<(), String> {
    let cases = [
        ("v-null", Value::Null),
        ("v-bool", json!(false)),
        ("v-num", json!(0)),
        ("v-str", json!("")),
        ("v-arr", json!([])),
        ("v-obj", json!({})),
    ];

    for (id, payload) in cases {
        let raw = result_event(id, Ok(payload.clone()));
        let obj = parse_object(&raw, id)?;
        assert_eq!(obj.len(), 4);
        assert_eq!(obj.get("cap"), Some(&json!("result")));
        assert_eq!(obj.get("id"), Some(&json!(id)));
        assert_eq!(obj.get("ok"), Some(&json!(true)));
        assert_eq!(obj.get("value"), Some(&payload));
        assert!(!obj.contains_key("error"));
        assert!(!obj.contains_key("reason"));
    }

    Ok(())
}

#[test]
fn section3_cap_error_equality_distinguishes_bare_empty_and_standardized_reasons() {
    let bare_vs_empty = [
        (CapError::denied(), CapError::denied_with("")),
        (CapError::unknown(), CapError::unknown_with("")),
        (CapError::bad_args(), CapError::bad_args_with("")),
        (CapError::failed(), CapError::failed_with("")),
        (CapError::actor_denied(), CapError::actor_denied_with("")),
        (
            CapError::outside_ceiling(),
            CapError::outside_ceiling_with(""),
        ),
    ];

    for (bare, empty_reason) in bare_vs_empty {
        assert_eq!(bare.code(), empty_reason.code());
        assert!(bare.reason().is_none());
        assert_eq!(empty_reason.reason().map(String::as_str), Some(""));
        assert_ne!(
            bare, empty_reason,
            "reason: None must remain distinct from reason: Some(\"\")"
        );
    }

    let standardized_pairs = [
        (
            CapError::device_lacks_affordance(),
            CapError::unknown_with("device_lacks_affordance"),
        ),
        (
            CapError::asr_unavailable(),
            CapError::failed_with("asr_unavailable"),
        ),
        (
            CapError::consent_required(),
            CapError::denied_with("consent_required"),
        ),
        (
            CapError::isolation_boundary_violation(),
            CapError::denied_with("isolation_boundary_violation"),
        ),
        (
            CapError::os_permission_denied(),
            CapError::denied_with("os_permission_denied"),
        ),
        (
            CapError::precision_ceiling(),
            CapError::outside_ceiling_with("precision_ceiling"),
        ),
        (CapError::no_fix(), CapError::failed_with("no_fix")),
    ];

    for (named, constructed) in standardized_pairs {
        assert_eq!(named, constructed);
    }

    assert_ne!(
        CapError::consent_required(),
        CapError::os_permission_denied()
    );
    assert_ne!(CapError::asr_unavailable(), CapError::no_fix());
    assert_ne!(CapError::denied(), CapError::result_too_large());
}

#[test]
fn section3_cap_ledger_decide_for_accumulates_mixed_actor_outcomes_and_matches_decide() {
    let mut grants = BTreeSet::new();
    grants.insert(String::from("chat.say"));
    let mut ledger = CapLedger::new(grants, false);

    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(ledger.decide_for("chat.say", true), Decision::Allow);
    assert_eq!(ledger.decide("chat.say"), Decision::Allow);
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );

    let chat_usage = ledger.usage().get("chat.say");
    assert!(chat_usage.is_some());
    if let Some(record) = chat_usage {
        assert_eq!(record.allowed, 2);
        assert_eq!(record.denied, 2);
    }

    // `decide` and `decide_for(_, true)` produce identical denials for an ungranted cap.
    assert_eq!(
        ledger.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
    assert_eq!(
        ledger.decide_for("time.now", true),
        Decision::Deny(CapError::denied())
    );
    let time_usage = ledger.usage().get("time.now");
    assert!(time_usage.is_some());
    if let Some(record) = time_usage {
        assert_eq!(record.allowed, 0);
        assert_eq!(record.denied, 2);
    }
}
