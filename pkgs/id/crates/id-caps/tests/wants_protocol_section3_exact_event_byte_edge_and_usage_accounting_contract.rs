//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes):
//! - Exact `MAX_EVENT_BYTES` (65,536 vs 65,537) byte-edge boundary for both `Ok(value)` and
//!   `Err(CapError::failed_with(reason))` in `result_event`
//! - `CapLedger::usage` multi-call accounting: distinct unknown names collapse into one
//!   `UNKNOWN_CAP_USAGE_KEY` (`"<unknown>"`) bucket, and denied actor calls increment `denied`
//!   without minting a durable grant under `grant_on_use`
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY, result_event,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn result_event_exact_max_event_bytes_edge_for_ok_and_err_reason() -> TestResult {
    // Measure exact envelope overhead for Ok("") and Err(failed_with("")).
    let ok_empty = result_event("r0", Ok(serde_json::json!("")));
    let ok_pad = MAX_EVENT_BYTES - ok_empty.len();
    let ok_exact = result_event("r0", Ok(serde_json::json!("x".repeat(ok_pad))));
    assert_eq!(ok_exact.len(), MAX_EVENT_BYTES);
    let ok_exact_json: serde_json::Value = serde_json::from_str(&ok_exact)?;
    assert_eq!(ok_exact_json["ok"], true);
    assert_eq!(ok_exact_json["id"], "r0");

    let ok_over = result_event("r0", Ok(serde_json::json!("x".repeat(ok_pad + 1))));
    let ok_over_json: serde_json::Value = serde_json::from_str(&ok_over)?;
    assert_eq!(
        ok_over_json,
        serde_json::json!({"cap":"result","id":"r0","ok":false,"error":"result_too_large"})
    );

    let err_empty = result_event("r1", Err(CapError::failed_with("")));
    let err_pad = MAX_EVENT_BYTES - err_empty.len();
    let err_exact = result_event("r1", Err(CapError::failed_with("y".repeat(err_pad))));
    assert_eq!(err_exact.len(), MAX_EVENT_BYTES);
    let err_exact_json: serde_json::Value = serde_json::from_str(&err_exact)?;
    assert_eq!(err_exact_json["ok"], false);
    assert_eq!(err_exact_json["error"], "failed");
    assert_eq!(err_exact_json["reason"], "y".repeat(err_pad));

    let err_over = result_event("r1", Err(CapError::failed_with("y".repeat(err_pad + 1))));
    let err_over_json: serde_json::Value = serde_json::from_str(&err_over)?;
    assert_eq!(
        err_over_json,
        serde_json::json!({"cap":"result","id":"r1","ok":false,"error":"result_too_large"})
    );
    assert!(err_over_json.get("reason").is_none());
    Ok(())
}

#[test]
fn cap_ledger_usage_aggregates_distinct_unknown_names_and_tracks_mixed_decisions() {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);

    // Multiple distinct unknown names collapse into a single "<unknown>" usage entry.
    for fake in ["fake.a", "fake.b", "fake.c"] {
        assert_eq!(ledger.decide(fake), Decision::Deny(CapError::unknown()));
    }
    assert_eq!(ledger.usage().len(), 1);
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 3,
        })
    );

    // Refused actor increments denied and never mints a grant even with grant_on_use=true.
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("chat.say"));

    // Subsequent permitted calls mint the grant on first allow, then reuse Allow.
    assert_eq!(ledger.decide_for("chat.say", true), Decision::AllowAndGrant);
    assert_eq!(ledger.decide_for("chat.say", true), Decision::Allow);
    assert_eq!(
        ledger.usage().get("chat.say"),
        Some(&CapUsage {
            allowed: 2,
            denied: 1,
        })
    );
}
