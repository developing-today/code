//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (Response Events and Error Codes):
//! exact `MAX_EVENT_BYTES` boundary behavior in `result_event` (for both `Ok(value)` and
//! `Err(CapError::*_with(reason))`), omission of `"reason"` on `result_too_large` fallback,
//! and the documented asymmetry in `subscription_refused_event` (no `MAX_EVENT_BYTES` cap).
//!
//! Refs #31813

use id_caps::world_caps::{
    CapError, MAX_EVENT_BYTES, result_event, subscription_refused_event,
};
use serde_json::{Value, json};

fn parse_json_object(raw: &str) -> Result<serde_json::Map<String, Value>, String> {
    let parsed: Value = serde_json::from_str(raw)
        .map_err(|err| format!("expected valid JSON event, got error: {err}"))?;
    match parsed {
        Value::Object(map) => Ok(map),
        other => Err(format!("expected JSON object event, got: {other}")),
    }
}

#[test]
fn result_event_ok_exact_max_event_bytes_boundary_and_plus_one_fallback() -> Result<(), String> {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    let id = "req-ok-boundary";
    let empty_serialized = result_event(id, Ok(json!("")));
    let overhead = empty_serialized.len();
    assert!(overhead < MAX_EVENT_BYTES);

    let exact_payload = "a".repeat(MAX_EVENT_BYTES - overhead);
    let exact_raw = result_event(id, Ok(json!(exact_payload)));
    assert_eq!(exact_raw.len(), MAX_EVENT_BYTES);

    let exact_obj = parse_json_object(&exact_raw)?;
    assert_eq!(exact_obj.get("cap").and_then(Value::as_str), Some("result"));
    assert_eq!(exact_obj.get("id").and_then(Value::as_str), Some(id));
    assert_eq!(exact_obj.get("ok").and_then(Value::as_bool), Some(true));
    assert_eq!(
        exact_obj.get("value").and_then(Value::as_str),
        Some(exact_payload.as_str())
    );
    assert!(exact_obj.get("error").is_none());
    assert!(exact_obj.get("reason").is_none());

    let over_payload = "a".repeat(MAX_EVENT_BYTES - overhead + 1);
    let over_raw = result_event(id, Ok(json!(over_payload)));
    assert!(over_raw.len() < MAX_EVENT_BYTES);

    let over_obj = parse_json_object(&over_raw)?;
    assert_eq!(over_obj.get("cap").and_then(Value::as_str), Some("result"));
    assert_eq!(over_obj.get("id").and_then(Value::as_str), Some(id));
    assert_eq!(over_obj.get("ok").and_then(Value::as_bool), Some(false));
    assert_eq!(
        over_obj.get("error").and_then(Value::as_str),
        Some("result_too_large")
    );
    assert!(over_obj.get("value").is_none());
    assert!(over_obj.get("reason").is_none());
    Ok(())
}

#[test]
fn result_event_err_with_large_reason_exact_boundary_for_all_six_constructors() -> Result<(), String>
{
    let cases: [(&str, fn(String) -> CapError); 6] = [
        ("cap_denied", CapError::denied_with),
        ("unknown_cap", CapError::unknown_with),
        ("bad_args", CapError::bad_args_with),
        ("failed", CapError::failed_with),
        ("actor_denied", CapError::actor_denied_with),
        ("outside_ceiling", CapError::outside_ceiling_with),
    ];

    let id = "req-err-boundary";
    for (expected_code, ctor) in cases {
        let empty_raw = result_event(id, Err(ctor(String::new())));
        let overhead = empty_raw.len();
        assert!(overhead < MAX_EVENT_BYTES);

        let exact_reason = "r".repeat(MAX_EVENT_BYTES - overhead);
        let exact_raw = result_event(id, Err(ctor(exact_reason.clone())));
        assert_eq!(exact_raw.len(), MAX_EVENT_BYTES);

        let exact_obj = parse_json_object(&exact_raw)?;
        assert_eq!(exact_obj.get("cap").and_then(Value::as_str), Some("result"));
        assert_eq!(exact_obj.get("id").and_then(Value::as_str), Some(id));
        assert_eq!(exact_obj.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            exact_obj.get("error").and_then(Value::as_str),
            Some(expected_code)
        );
        assert_eq!(
            exact_obj.get("reason").and_then(Value::as_str),
            Some(exact_reason.as_str())
        );

        let over_reason = "r".repeat(MAX_EVENT_BYTES - overhead + 1);
        let over_raw = result_event(id, Err(ctor(over_reason)));
        let over_obj = parse_json_object(&over_raw)?;
        assert_eq!(over_obj.get("cap").and_then(Value::as_str), Some("result"));
        assert_eq!(over_obj.get("id").and_then(Value::as_str), Some(id));
        assert_eq!(over_obj.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            over_obj.get("error").and_then(Value::as_str),
            Some("result_too_large")
        );
        assert!(over_obj.get("reason").is_none());
    }
    Ok(())
}

#[test]
fn subscription_refused_event_omits_max_event_bytes_fallback_for_oversized_reasons()
-> Result<(), String> {
    let cases: [(&str, fn(String) -> CapError); 6] = [
        ("cap_denied", CapError::denied_with),
        ("unknown_cap", CapError::unknown_with),
        ("bad_args", CapError::bad_args_with),
        ("failed", CapError::failed_with),
        ("actor_denied", CapError::actor_denied_with),
        ("outside_ceiling", CapError::outside_ceiling_with),
    ];

    let spec = "time.tick:1000";
    let oversized_reason = "x".repeat(MAX_EVENT_BYTES + 256);

    for (expected_code, ctor) in cases {
        let err = ctor(oversized_reason.clone());
        let raw = subscription_refused_event(spec, &err);
        assert!(raw.len() > MAX_EVENT_BYTES);

        let obj = parse_json_object(&raw)?;
        assert_eq!(
            obj.get("cap").and_then(Value::as_str),
            Some("subscription")
        );
        assert_eq!(obj.get("spec").and_then(Value::as_str), Some(spec));
        assert_eq!(obj.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            obj.get("error").and_then(Value::as_str),
            Some(expected_code)
        );
        assert_eq!(
            obj.get("reason").and_then(Value::as_str),
            Some(oversized_reason.as_str())
        );
    }
    Ok(())
}

#[test]
fn all_seven_reasonless_cap_errors_omit_reason_in_result_and_subscription_events()
-> Result<(), String> {
    let cases: [(&str, CapError); 7] = [
        ("cap_denied", CapError::denied()),
        ("unknown_cap", CapError::unknown()),
        ("bad_args", CapError::bad_args()),
        ("failed", CapError::failed()),
        ("actor_denied", CapError::actor_denied()),
        ("outside_ceiling", CapError::outside_ceiling()),
        ("result_too_large", CapError::result_too_large()),
    ];

    for (expected_code, err) in cases {
        assert_eq!(err.code(), expected_code);
        assert!(err.reason().is_none());

        let sub_raw = subscription_refused_event("loc.watch:5000", &err);
        let sub_obj = parse_json_object(&sub_raw)?;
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
        assert!(sub_obj.get("reason").is_none());

        let res_raw = result_event("req-plain", Err(err));
        let res_obj = parse_json_object(&res_raw)?;
        assert_eq!(res_obj.get("cap").and_then(Value::as_str), Some("result"));
        assert_eq!(res_obj.get("id").and_then(Value::as_str), Some("req-plain"));
        assert_eq!(res_obj.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            res_obj.get("error").and_then(Value::as_str),
            Some(expected_code)
        );
        assert!(res_obj.get("reason").is_none());
    }
    Ok(())
}

#[test]
fn result_event_oversized_id_still_emits_result_too_large_shape() -> Result<(), String> {
    let long_id = "i".repeat(MAX_EVENT_BYTES);
    let raw = result_event(&long_id, Ok(json!(null)));
    assert!(raw.len() > MAX_EVENT_BYTES);

    let obj = parse_json_object(&raw)?;
    assert_eq!(obj.get("cap").and_then(Value::as_str), Some("result"));
    assert_eq!(obj.get("id").and_then(Value::as_str), Some(long_id.as_str()));
    assert_eq!(obj.get("ok").and_then(Value::as_bool), Some(false));
    assert_eq!(
        obj.get("error").and_then(Value::as_str),
        Some("result_too_large")
    );
    assert!(obj.get("value").is_none());
    assert!(obj.get("reason").is_none());
    Ok(())
}
