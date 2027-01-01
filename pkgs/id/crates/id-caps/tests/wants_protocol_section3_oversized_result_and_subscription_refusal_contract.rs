//! Contract tests for `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes` — `result_event`
//! oversized `MAX_EVENT_BYTES` fallback and `subscription_refused_event` wire format):
//! - `result_event(id, Ok(value))` emits `cap="result"`, `ok=true`, `value`
//! - `result_event(id, Err(err))` emits `cap="result"`, `ok=false`, `error`, and optional `reason`
//! - Oversized `Ok(large)` and `Err(large_reason)` exceeding `MAX_EVENT_BYTES` (`65_536`) collapse
//!   to `error="result_too_large"` with no `"reason"` field
//! - `subscription_refused_event` emits `cap="subscription"`, `spec`, `ok=false`, `error`, and
//!   optional `reason` without `MAX_EVENT_BYTES` replacement
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{CapError, MAX_EVENT_BYTES, result_event, subscription_refused_event};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn result_event_collapses_oversized_ok_and_err_to_result_too_large_without_reason() -> TestResult {
    let ok_json: Value = serde_json::from_str(&result_event("r1", Ok(json!({"n": 7}))))?;
    assert_eq!(ok_json["cap"], "result");
    assert_eq!(ok_json["id"], "r1");
    assert_eq!(ok_json["ok"], true);
    assert_eq!(ok_json["value"]["n"], 7);

    let big = "x".repeat(MAX_EVENT_BYTES);

    let oversized_ok: Value = serde_json::from_str(&result_event("r2", Ok(json!(big))))?;
    assert_eq!(oversized_ok["cap"], "result");
    assert_eq!(oversized_ok["id"], "r2");
    assert_eq!(oversized_ok["ok"], false);
    assert_eq!(oversized_ok["error"], "result_too_large");
    assert!(oversized_ok.get("reason").is_none());

    let oversized_err: Value =
        serde_json::from_str(&result_event("r3", Err(CapError::failed_with(big))))?;
    assert_eq!(oversized_err["cap"], "result");
    assert_eq!(oversized_err["id"], "r3");
    assert_eq!(oversized_err["ok"], false);
    assert_eq!(oversized_err["error"], "result_too_large");
    assert!(oversized_err.get("reason").is_none());
    Ok(())
}

#[test]
fn subscription_refused_event_wire_format_and_optional_reason() -> TestResult {
    let plain: Value =
        serde_json::from_str(&subscription_refused_event("players", &CapError::denied()))?;
    assert_eq!(plain["cap"], "subscription");
    assert_eq!(plain["spec"], "players");
    assert_eq!(plain["ok"], false);
    assert_eq!(plain["error"], "cap_denied");
    assert!(plain.get("reason").is_none());

    let with_reason: Value = serde_json::from_str(&subscription_refused_event(
        "loc.watch:5000",
        &CapError::precision_ceiling(),
    ))?;
    assert_eq!(with_reason["cap"], "subscription");
    assert_eq!(with_reason["spec"], "loc.watch:5000");
    assert_eq!(with_reason["ok"], false);
    assert_eq!(with_reason["error"], "outside_ceiling");
    assert_eq!(with_reason["reason"], "precision_ceiling");
    Ok(())
}
