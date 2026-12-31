//! Contract tests for `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes` — `result_event`
//! wire format, `MAX_EVENT_BYTES` oversize fallback, and `subscription_refused_event`):
//! - `result_event` emits `{"cap":"result","id":...,"ok":true,"value":...}` on success and
//!   `{"cap":"result","id":...,"ok":false,"error":...}` with optional `"reason"` on failure
//! - Oversized `result_event` payloads (both `Ok` value and `Err` with oversized reason) fall back
//!   to `{"cap":"result","id":...,"ok":false,"error":"result_too_large"}` without `"reason"`
//! - `subscription_refused_event` emits `{"cap":"subscription","spec":...,"ok":false,"error":...}`
//!   with optional `"reason"`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CapError, MAX_EVENT_BYTES, result_event, subscription_refused_event,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn result_event_wire_format_and_oversize_fallback() -> TestResult {
    let ok_json: serde_json::Value =
        serde_json::from_str(&result_event("r1", Ok(serde_json::json!({"ms": 42}))))?;
    assert_eq!(ok_json["cap"], "result");
    assert_eq!(ok_json["id"], "r1");
    assert_eq!(ok_json["ok"], true);
    assert_eq!(ok_json["value"]["ms"], 42);

    let err_plain: serde_json::Value =
        serde_json::from_str(&result_event("r2", Err(CapError::denied())))?;
    assert_eq!(err_plain["ok"], false);
    assert_eq!(err_plain["error"], "cap_denied");
    assert!(err_plain.get("reason").is_none());

    let err_reason: serde_json::Value =
        serde_json::from_str(&result_event("r3", Err(CapError::consent_required())))?;
    assert_eq!(err_reason["error"], "cap_denied");
    assert_eq!(err_reason["reason"], "consent_required");

    let huge = "x".repeat(MAX_EVENT_BYTES + 1);
    let huge_ok: serde_json::Value =
        serde_json::from_str(&result_event("r4", Ok(serde_json::json!(huge))))?;
    assert_eq!(huge_ok["ok"], false);
    assert_eq!(huge_ok["error"], "result_too_large");
    assert!(huge_ok.get("reason").is_none());

    let huge_err: serde_json::Value = serde_json::from_str(&result_event(
        "r5",
        Err(CapError::failed_with("y".repeat(MAX_EVENT_BYTES + 1))),
    ))?;
    assert_eq!(huge_err["ok"], false);
    assert_eq!(huge_err["error"], "result_too_large");
    assert!(huge_err.get("reason").is_none());
    Ok(())
}

#[test]
fn subscription_refused_event_wire_format_with_and_without_reason() -> TestResult {
    let plain: serde_json::Value =
        serde_json::from_str(&subscription_refused_event("players", &CapError::denied()))?;
    assert_eq!(plain["cap"], "subscription");
    assert_eq!(plain["spec"], "players");
    assert_eq!(plain["ok"], false);
    assert_eq!(plain["error"], "cap_denied");
    assert!(plain.get("reason").is_none());

    let with_reason: serde_json::Value = serde_json::from_str(&subscription_refused_event(
        "loc.watch:5000",
        &CapError::precision_ceiling(),
    ))?;
    assert_eq!(with_reason["error"], "outside_ceiling");
    assert_eq!(with_reason["reason"], "precision_ceiling");
    Ok(())
}
