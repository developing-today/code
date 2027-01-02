//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`subscription_refused_event`
//! and `result_event` wire JSON escaping), pinning round-trip preservation of
//! quotes, backslashes, control characters, and Unicode across `spec`, `id`,
//! and `reason`, plus all 7 `CapError` variants through `subscription_refused_event`.

use anyhow::Result;
use id_caps::world_caps::{CapError, result_event, subscription_refused_event};
use serde_json::Value;

#[test]
fn subscription_refused_event_round_trips_all_seven_cap_error_codes() -> Result<()> {
    let cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    for (err, expected_wire) in cases {
        let raw = subscription_refused_event("time.tick:1000", &err);
        let parsed: Value = serde_json::from_str(&raw)?;
        assert_eq!(
            parsed.get("cap").and_then(Value::as_str),
            Some("subscription")
        );
        assert_eq!(
            parsed.get("spec").and_then(Value::as_str),
            Some("time.tick:1000")
        );
        assert_eq!(parsed.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            parsed.get("error").and_then(Value::as_str),
            Some(expected_wire)
        );
        assert!(parsed.get("reason").is_none());
    }
    Ok(())
}

#[test]
fn subscription_refused_event_escapes_special_chars_in_spec_and_reason() -> Result<()> {
    let tricky_spec = "spec\"with\\slash\tand\nnewline\u{2603}";
    let tricky_reason = "reason:\"quoted\"\\line1\nline2\u{1F680}";
    let raw = subscription_refused_event(tricky_spec, &CapError::denied_with(tricky_reason));
    let parsed: Value = serde_json::from_str(&raw)?;
    assert_eq!(
        parsed.get("spec").and_then(Value::as_str),
        Some(tricky_spec)
    );
    assert_eq!(
        parsed.get("error").and_then(Value::as_str),
        Some("cap_denied")
    );
    assert_eq!(
        parsed.get("reason").and_then(Value::as_str),
        Some(tricky_reason)
    );
    Ok(())
}

#[test]
fn result_event_escapes_special_chars_in_id_and_reason_without_breaking_json() -> Result<()> {
    let tricky_id = "req-\"quote\"-\\-é";
    let tricky_reason = "actor\tdenied\n\"policy\"";
    let raw = result_event(tricky_id, Err(CapError::actor_denied_with(tricky_reason)));
    let parsed: Value = serde_json::from_str(&raw)?;
    assert_eq!(parsed.get("cap").and_then(Value::as_str), Some("result"));
    assert_eq!(parsed.get("id").and_then(Value::as_str), Some(tricky_id));
    assert_eq!(parsed.get("ok").and_then(Value::as_bool), Some(false));
    assert_eq!(
        parsed.get("error").and_then(Value::as_str),
        Some("actor_denied")
    );
    assert_eq!(
        parsed.get("reason").and_then(Value::as_str),
        Some(tricky_reason)
    );
    Ok(())
}
