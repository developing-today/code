//! Contract tests pinning `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes`):
//! - `result_event` exact `MAX_EVENT_BYTES` (65,536-byte) boundary and oversized error replacement.
//! - `CapLedger::set_allowed` unknown-name filtering, `set_granted`, and `is_granted`/`effective`
//!   parity across wildcard `*` and sensor capabilities.
//! - `CapLedger::decide_for` `UNKNOWN_CAP_USAGE_KEY` aggregation and non-mutating denials across
//!   precedence tiers 1–7.
//! - `validate_grant_names` and `validate_ceiling_names` wildcard and unknown-cap diagnostics.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY,
    is_sensor_cap, result_event, validate_ceiling_names, validate_grant_names,
};

#[test]
fn result_event_max_event_bytes_exact_boundary_and_oversized_error_replacement()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    let empty_frame = result_event("r1", Ok(serde_json::Value::String(String::new())));
    let overhead = empty_frame.len();
    assert!(overhead < MAX_EVENT_BYTES);

    let exact_payload = "a".repeat(MAX_EVENT_BYTES.saturating_sub(overhead));
    let exact_frame = result_event("r1", Ok(serde_json::Value::String(exact_payload.clone())));
    assert_eq!(exact_frame.len(), MAX_EVENT_BYTES);

    let exact_json: serde_json::Value = serde_json::from_str(&exact_frame)?;
    let exact_obj = exact_json
        .as_object()
        .ok_or("expected JSON object for exact-size result_event")?;
    assert_eq!(exact_obj.len(), 4);
    assert_eq!(exact_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(exact_obj.get("id"), Some(&serde_json::json!("r1")));
    assert_eq!(exact_obj.get("ok"), Some(&serde_json::json!(true)));
    assert_eq!(
        exact_obj.get("value"),
        Some(&serde_json::Value::String(exact_payload))
    );

    let over_payload = "a".repeat(MAX_EVENT_BYTES.saturating_sub(overhead).saturating_add(1));
    let over_frame = result_event("r1", Ok(serde_json::Value::String(over_payload)));
    let over_json: serde_json::Value = serde_json::from_str(&over_frame)?;
    let over_obj = over_json
        .as_object()
        .ok_or("expected JSON object for oversized ok result_event")?;
    assert_eq!(over_obj.len(), 4);
    assert_eq!(over_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(over_obj.get("id"), Some(&serde_json::json!("r1")));
    assert_eq!(over_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(
        over_obj.get("error"),
        Some(&serde_json::json!("result_too_large"))
    );
    assert!(!over_obj.contains_key("value"));
    assert!(!over_obj.contains_key("reason"));

    let oversized_err = CapError::failed_with("x".repeat(MAX_EVENT_BYTES));
    let err_frame = result_event("r2", Err(oversized_err));
    let err_json: serde_json::Value = serde_json::from_str(&err_frame)?;
    let err_obj = err_json
        .as_object()
        .ok_or("expected JSON object for oversized err result_event")?;
    assert_eq!(err_obj.len(), 4);
    assert_eq!(err_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(err_obj.get("id"), Some(&serde_json::json!("r2")));
    assert_eq!(err_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(
        err_obj.get("error"),
        Some(&serde_json::json!("result_too_large"))
    );
    assert!(!err_obj.contains_key("reason"));

    Ok(())
}

#[test]
fn cap_ledger_set_allowed_filters_unknown_and_set_granted_effective_parity() {
    assert!(!is_sensor_cap("kv.get"));
    assert!(is_sensor_cap("loc.watch"));
    assert!(is_sensor_cap("speech.transcribe"));

    let mut ledger = CapLedger::new(
        BTreeSet::from([String::from("*"), String::from("loc.watch")]),
        false,
    );
    ledger.set_allowed(BTreeSet::from([
        String::from("kv.get"),
        String::from("loc.watch"),
        String::from("speech.transcribe"),
        String::from("not.a.real.cap"),
    ]));

    assert_eq!(
        ledger.allowed(),
        &BTreeSet::from([
            String::from("kv.get"),
            String::from("loc.watch"),
            String::from("speech.transcribe"),
        ])
    );

    let effective = ledger.effective();
    assert_eq!(
        effective,
        BTreeSet::from([String::from("kv.get"), String::from("loc.watch")])
    );

    for cap in ["kv.get", "loc.watch", "speech.transcribe", "not.a.real.cap"] {
        assert_eq!(ledger.is_granted(cap), effective.contains(cap));
    }

    ledger.set_granted(BTreeSet::from([String::from("speech.transcribe")]));
    let updated_effective = ledger.effective();
    assert_eq!(
        updated_effective,
        BTreeSet::from([String::from("speech.transcribe")])
    );
    for cap in ["kv.get", "loc.watch", "speech.transcribe", "not.a.real.cap"] {
        assert_eq!(ledger.is_granted(cap), updated_effective.contains(cap));
    }
}

#[test]
fn cap_ledger_unknown_usage_aggregation_and_non_mutating_denials() {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    assert!(ledger.grant_on_use());

    assert_eq!(
        ledger.decide_for("bogus.one", true),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("bogus.two", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(ledger.usage().len(), 1);
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );

    ledger.set_allowed(BTreeSet::from([
        String::from("kv.get"),
        String::from("loc.watch"),
    ]));

    assert_eq!(
        ledger.decide_for("kv.set", true),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.decide_for("kv.get", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(
        ledger.decide_for("loc.watch", true),
        Decision::Deny(CapError::consent_required())
    );
    assert!(ledger.granted().is_empty());

    assert_eq!(ledger.decide_for("kv.get", true), Decision::AllowAndGrant);
    assert!(ledger.granted().contains("kv.get"));
    assert_eq!(
        ledger.usage().get("kv.get"),
        Some(&CapUsage {
            allowed: 1,
            denied: 1,
        })
    );

    assert_eq!(ledger.decide_for("kv.get", true), Decision::Allow);
    assert_eq!(
        ledger.usage().get("kv.get"),
        Some(&CapUsage {
            allowed: 2,
            denied: 1,
        })
    );
    assert_eq!(
        ledger.usage().get("loc.watch"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
    assert_eq!(
        ledger.usage().get("kv.set"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
}

#[test]
fn validate_grant_names_and_validate_ceiling_names_contracts() {
    assert!(
        validate_grant_names(&[
            String::from("*"),
            String::from("kv.get"),
            String::from("loc.watch"),
        ])
        .is_ok()
    );

    let grant_err = validate_grant_names(&[String::from("kv.get"), String::from("fake.cap")]);
    assert!(grant_err.is_err());
    if let Err(err) = grant_err {
        let msg = format!("{err}");
        assert!(msg.contains("unknown capability"));
        assert!(msg.contains("fake.cap"));
    }

    assert!(validate_ceiling_names(&[String::from("kv.get"), String::from("loc.watch")]).is_ok());

    let wildcard_ceiling_err = validate_ceiling_names(&[String::from("*")]);
    assert!(wildcard_ceiling_err.is_err());
    if let Err(err) = wildcard_ceiling_err {
        let msg = format!("{err}");
        assert!(msg.contains("a capability ceiling lists names; `*` only grants"));
    }

    let unknown_ceiling_err =
        validate_ceiling_names(&[String::from("kv.get"), String::from("fake.ceiling")]);
    assert!(unknown_ceiling_err.is_err());
    if let Err(err) = unknown_ceiling_err {
        let msg = format!("{err}");
        assert!(msg.contains("unknown capability"));
        assert!(msg.contains("fake.ceiling"));
    }
}
