//! Contract tests pinning `WANTS_PROTOCOL.md` §3 (`CapLedger::decide_for`
//! actor-scope precedence across Steps 1–5, wildcard + selective sensor grant
//! expansion, `result_event` / `subscription_refused_event` JSON escaping and
//! `result_too_large` fallback wire shape, and `validate_grant_names` vs
//! `validate_ceiling_names` error contracts) against `id_caps::world_caps`.

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY,
    catalog_names, is_sensor_cap, result_event, subscription_refused_event, validate_ceiling_names,
    validate_grant_names,
};

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn decide_for_actor_permits_false_respects_steps_one_and_two_and_never_mints_grants() {
    let mut allowed = string_set(&["chat.say", "time.now", "loc.position"]);
    // Include chat.say, time.now, loc.position in ceiling; exclude http.fetch.
    let mut ledger = CapLedger::new(string_set(&["chat.say", "loc.position"]), true);
    ledger.set_allowed(allowed.clone());

    // Step 1 beats Step 3: unknown cap with actor_permits == false -> Unknown.
    assert_eq!(
        ledger.decide_for("nonexistent.cap", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // Step 2 beats Step 3: outside-ceiling cap with actor_permits == false -> OutsideCeiling.
    assert_eq!(
        ledger.decide_for("http.fetch", false),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.usage().get("http.fetch"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // Step 3 beats Step 4 (explicit grant) and Step 6 (grant_on_use):
    // neither an explicitly granted cap nor an ungranted cap with grant_on_use == true
    // is allowed when actor_permits == false, and no durable grant is minted.
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(
        ledger.decide_for("loc.position", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("time.now"));
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // Wildcard grant also loses to Step 3 when actor_permits == false.
    ledger.set_granted(string_set(&["*"]));
    allowed.insert("random.u64".to_owned());
    ledger.set_allowed(allowed);
    assert_eq!(
        ledger.decide_for("random.u64", false),
        Decision::Deny(CapError::actor_denied())
    );
}

#[test]
fn wildcard_plus_selective_sensor_grant_expands_only_explicit_sensor() {
    let all_caps: BTreeSet<String> = catalog_names().into_iter().map(str::to_owned).collect();
    let mut ledger = CapLedger::new(string_set(&["*", "loc.position"]), true);
    ledger.set_allowed(all_caps.clone());

    let effective = ledger.effective();
    for cap in &all_caps {
        if is_sensor_cap(cap) {
            if cap == "loc.position" {
                assert!(effective.contains(cap));
                assert_eq!(ledger.decide(cap), Decision::Allow);
            } else {
                assert!(
                    !effective.contains(cap),
                    "wildcard must not expand to ungranted sensor cap {cap}"
                );
                assert_eq!(
                    ledger.decide(cap),
                    Decision::Deny(CapError::consent_required())
                );
                assert!(!ledger.granted().contains(cap));
            }
        } else {
            assert!(
                effective.contains(cap),
                "wildcard must expand to allowed non-sensor cap {cap}"
            );
        }
    }
}

#[test]
fn result_and_subscription_events_preserve_escaped_ids_and_exact_fallback_keys()
-> Result<(), Box<dyn Error>> {
    let special_id = r#"req-"quote"\slash-🚀"#;

    let ok_raw = result_event(special_id, Ok(serde_json::Value::Null));
    let ok_json: serde_json::Value = serde_json::from_str(&ok_raw)?;
    let ok_obj = ok_json
        .as_object()
        .ok_or("expected JSON object for ok result_event")?;
    assert_eq!(ok_obj.len(), 4);
    assert_eq!(ok_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(ok_obj.get("id"), Some(&serde_json::json!(special_id)));
    assert_eq!(ok_obj.get("ok"), Some(&serde_json::json!(true)));
    assert_eq!(ok_obj.get("value"), Some(&serde_json::Value::Null));

    // Stale pre-restart refusal wire shape: actor_denied + reason "restarted".
    let err_raw = result_event(special_id, Err(CapError::actor_denied_with("restarted")));
    let err_json: serde_json::Value = serde_json::from_str(&err_raw)?;
    let err_obj = err_json
        .as_object()
        .ok_or("expected JSON object for error result_event")?;
    assert_eq!(err_obj.len(), 5);
    assert_eq!(err_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(err_obj.get("id"), Some(&serde_json::json!(special_id)));
    assert_eq!(err_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(
        err_obj.get("error"),
        Some(&serde_json::json!("actor_denied"))
    );
    assert_eq!(
        err_obj.get("reason"),
        Some(&serde_json::json!("restarted"))
    );

    // Oversized Ok payload degrades to exact 4-key result_too_large event
    // with no "value" and no "reason".
    let oversized_val = serde_json::json!({"blob": "x".repeat(MAX_EVENT_BYTES)});
    let fallback_raw = result_event(special_id, Ok(oversized_val));
    assert!(fallback_raw.len() <= MAX_EVENT_BYTES);
    let fallback_json: serde_json::Value = serde_json::from_str(&fallback_raw)?;
    let fallback_obj = fallback_json
        .as_object()
        .ok_or("expected JSON object for fallback result_event")?;
    assert_eq!(fallback_obj.len(), 4);
    assert_eq!(fallback_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(
        fallback_obj.get("id"),
        Some(&serde_json::json!(special_id))
    );
    assert_eq!(fallback_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(
        fallback_obj.get("error"),
        Some(&serde_json::json!("result_too_large"))
    );
    assert!(!fallback_obj.contains_key("value"));
    assert!(!fallback_obj.contains_key("reason"));

    // subscription_refused_event preserves JSON-escaped spec and omits reason when None.
    let special_spec = r#"loc.watch:"quoted"\bad"#;
    let sub_no_reason = subscription_refused_event(special_spec, &CapError::denied());
    let sub_json: serde_json::Value = serde_json::from_str(&sub_no_reason)?;
    let sub_obj = sub_json
        .as_object()
        .ok_or("expected JSON object for subscription_refused_event")?;
    assert_eq!(sub_obj.len(), 4);
    assert_eq!(
        sub_obj.get("cap"),
        Some(&serde_json::json!("subscription"))
    );
    assert_eq!(sub_obj.get("spec"), Some(&serde_json::json!(special_spec)));
    assert_eq!(sub_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(sub_obj.get("error"), Some(&serde_json::json!("cap_denied")));
    assert!(!sub_obj.contains_key("reason"));
    Ok(())
}

#[test]
fn validate_grant_and_ceiling_names_enforce_wildcard_and_unknown_contracts()
-> Result<(), Box<dyn Error>> {
    let empty: Vec<String> = Vec::new();
    validate_grant_names(&empty)?;
    validate_ceiling_names(&empty)?;

    let all_known: Vec<String> = catalog_names().into_iter().map(str::to_owned).collect();
    validate_grant_names(&all_known)?;
    validate_ceiling_names(&all_known)?;

    // Wildcard is accepted in grants, rejected in ceilings.
    let with_wildcard = vec!["*".to_owned(), "chat.say".to_owned()];
    validate_grant_names(&with_wildcard)?;
    let ceil_err = match validate_ceiling_names(&with_wildcard) {
        Ok(()) => return Err("expected wildcard ceiling to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{ceil_err:#}").contains("only grants"),
        "unexpected wildcard ceiling error: {ceil_err:#}"
    );

    // Unknown capability names fail both validators and name the first unknown entry.
    let with_unknown = vec![
        "chat.say".to_owned(),
        "first.bogus".to_owned(),
        "second.bogus".to_owned(),
    ];
    for result in [
        validate_grant_names(&with_unknown),
        validate_ceiling_names(&with_unknown),
    ] {
        let err = match result {
            Ok(()) => return Err("expected unknown cap name to fail".into()),
            Err(err) => err,
        };
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("unknown capability") && rendered.contains("\"first.bogus\""),
            "expected error naming first unknown cap, got: {rendered}"
        );
    }
    Ok(())
}
