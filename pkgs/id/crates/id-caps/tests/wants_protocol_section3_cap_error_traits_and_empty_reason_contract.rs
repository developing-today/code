//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`CapError` and
//! `CapErrorCode` value semantics and empty-string advisory reason handling),
//! pinning `Clone`/`PartialEq`/`Eq`/`Debug` on `CapError`, `Copy`/`PartialEq`/`Eq`
//! on `CapErrorCode`, and preservation of `Some("")` reason values in both
//! `result_event` and `subscription_refused_event`.

use anyhow::Result;
use id_caps::world_caps::{CapError, CapErrorCode, result_event, subscription_refused_event};
use serde_json::Value;

#[test]
fn cap_error_and_code_value_semantics_distinguish_code_and_reason() {
    let a = CapError::denied();
    let b = a.clone();
    assert_eq!(a, b);
    assert_ne!(a, CapError::denied_with("consent_required"));
    assert_eq!(
        CapError::denied_with("consent_required"),
        CapError::consent_required()
    );
    assert_ne!(CapError::denied(), CapError::actor_denied());
    assert!(!format!("{a:?}").is_empty());

    let code = CapErrorCode::OutsideCeiling;
    let copied = code;
    assert_eq!(code, copied);
    assert_ne!(code, CapErrorCode::Denied);
}

#[test]
fn empty_string_advisory_reason_is_preserved_as_present_json_string() -> Result<()> {
    let empty_err = CapError::failed_with("");
    assert_eq!(empty_err.code(), "failed");
    assert_eq!(empty_err.reason().map(String::as_str), Some(""));

    let res_raw = result_event("r-empty", Err(empty_err.clone()));
    let res_val: Value = serde_json::from_str(&res_raw)?;
    assert_eq!(res_val.get("cap").and_then(Value::as_str), Some("result"));
    assert_eq!(res_val.get("id").and_then(Value::as_str), Some("r-empty"));
    assert_eq!(res_val.get("ok").and_then(Value::as_bool), Some(false));
    assert_eq!(res_val.get("error").and_then(Value::as_str), Some("failed"));
    assert_eq!(res_val.get("reason").and_then(Value::as_str), Some(""));

    let sub_raw = subscription_refused_event("players", &empty_err);
    let sub_val: Value = serde_json::from_str(&sub_raw)?;
    assert_eq!(
        sub_val.get("cap").and_then(Value::as_str),
        Some("subscription")
    );
    assert_eq!(sub_val.get("spec").and_then(Value::as_str), Some("players"));
    assert_eq!(sub_val.get("ok").and_then(Value::as_bool), Some(false));
    assert_eq!(sub_val.get("error").and_then(Value::as_str), Some("failed"));
    assert_eq!(sub_val.get("reason").and_then(Value::as_str), Some(""));
    Ok(())
}

#[test]
fn standardized_constructors_equal_equivalent_with_constructors() {
    assert_eq!(
        CapError::device_lacks_affordance(),
        CapError::unknown_with("device_lacks_affordance")
    );
    assert_eq!(
        CapError::asr_unavailable(),
        CapError::failed_with("asr_unavailable")
    );
    assert_eq!(
        CapError::isolation_boundary_violation(),
        CapError::denied_with("isolation_boundary_violation")
    );
    assert_eq!(
        CapError::os_permission_denied(),
        CapError::denied_with("os_permission_denied")
    );
    assert_eq!(
        CapError::precision_ceiling(),
        CapError::outside_ceiling_with("precision_ceiling")
    );
    assert_eq!(CapError::no_fix(), CapError::failed_with("no_fix"));
}
