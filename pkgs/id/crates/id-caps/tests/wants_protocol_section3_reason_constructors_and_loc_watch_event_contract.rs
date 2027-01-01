//! Contract tests for `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes` — standardized
//! `CapError` advisory reason constructors, `subscription_refused_event`, and
//! `loc_watch_revocation_event`):
//! - All 7 standardized `CapError` constructors serialize to their documented wire `error` and
//!   advisory `"reason"` strings via `result_event`
//! - `loc_watch_revocation_event()` serializes
//!   `{"cap":"loc.watch","event":"revoked","reason":"consent_withdrawn"}`
//! - `subscription_refused_event` serializes `"cap":"subscription"`, `"spec"`, `"ok":false`,
//!   `"error"`, and advisory `"reason"` when provided
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CapError, loc_watch_revocation_event, result_event, subscription_refused_event,
};

#[test]
fn standardized_cap_error_reason_constructors_match_section_3() {
    let cases = [
        (
            CapError::device_lacks_affordance(),
            "unknown_cap",
            "device_lacks_affordance",
        ),
        (CapError::asr_unavailable(), "failed", "asr_unavailable"),
        (
            CapError::consent_required(),
            "cap_denied",
            "consent_required",
        ),
        (
            CapError::isolation_boundary_violation(),
            "cap_denied",
            "isolation_boundary_violation",
        ),
        (
            CapError::os_permission_denied(),
            "cap_denied",
            "os_permission_denied",
        ),
        (
            CapError::precision_ceiling(),
            "outside_ceiling",
            "precision_ceiling",
        ),
        (CapError::no_fix(), "failed", "no_fix"),
    ];

    for (err, wire_code, reason) in cases {
        let parsed: serde_json::Value =
            serde_json::from_str(&result_event("r1", Err(err))).unwrap_or_default();
        assert_eq!(
            parsed,
            serde_json::json!({
                "cap": "result",
                "id": "r1",
                "ok": false,
                "error": wire_code,
                "reason": reason
            })
        );
    }
}

#[test]
fn subscription_refused_and_loc_watch_revocation_events_match_section_3() {
    let revoked: serde_json::Value =
        serde_json::from_str(&loc_watch_revocation_event()).unwrap_or_default();
    assert_eq!(
        revoked,
        serde_json::json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        })
    );

    let refused: serde_json::Value = serde_json::from_str(&subscription_refused_event(
        "loc.watch",
        &CapError::consent_required(),
    ))
    .unwrap_or_default();
    assert_eq!(
        refused,
        serde_json::json!({
            "cap": "subscription",
            "spec": "loc.watch",
            "ok": false,
            "error": "cap_denied",
            "reason": "consent_required"
        })
    );
}
