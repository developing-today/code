//! Contract tests for `WANTS_PROTOCOL.md` Section 3
//! (`## 3. Response Events and Error Codes`).
//!
//! Pins the 7-step `CapLedger::decide_for` precedence ladder (including
//! `set_allowed` filtering of unknown names and `"*"`, sensor consent
//! immunity to `"*"` and `grant_on_use`, and durable `AllowAndGrant`
//! insertion), the `MAX_EVENT_BYTES` fallback asymmetry between `result_event`
//! (both `Ok` and oversized-reason `Err`) and `subscription_refused_event`,
//! and the 7 stable `CapErrorCode` wire codes.

use std::collections::BTreeSet;

use anyhow::Result;
use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_EVENT_BYTES, loc_watch_revocation_event, result_event,
    subscription_refused_event,
};

fn set_of(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|&s| s.to_owned()).collect()
}

#[test]
fn decide_for_enforces_seven_step_precedence_and_set_allowed_filtering() {
    // Steps 1-3: unknown beats ceiling/actor/grant; ceiling beats actor/grant; actor beats grant.
    let mut ledger = CapLedger::new(set_of(&["*", "world.info", "loc.watch"]), true);
    ledger.set_allowed(set_of(&["*", "nonexistent.cap", "world.info", "loc.watch"]));

    // 1. Unknown capability -> unknown_cap (even with "*" in allowed/granted, grant_on_use, !actor_permits)
    assert_eq!(
        ledger.decide_for("nonexistent.cap", false),
        Decision::Deny(CapError::unknown())
    );

    // 2. Known capability outside ceiling -> outside_ceiling (even with "*" and !actor_permits)
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // 3. Inside ceiling but !actor_permits -> actor_denied (even when explicitly granted)
    assert_eq!(
        ledger.decide_for("world.info", false),
        Decision::Deny(CapError::actor_denied())
    );

    // 4. Inside ceiling, actor_permits, explicitly granted (including sensor) -> Allow
    assert_eq!(ledger.decide_for("world.info", true), Decision::Allow);
    assert_eq!(ledger.decide_for("loc.watch", true), Decision::Allow);

    // 5. Ungranted sensor cap with "*" and grant_on_use=true -> consent_required (no durable grant)
    let mut sensor_ledger = CapLedger::new(set_of(&["*"]), true);
    sensor_ledger.set_allowed(set_of(&[
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
        "world.info",
    ]));
    for sensor in [
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert_eq!(
            sensor_ledger.decide_for(sensor, true),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!sensor_ledger.is_granted(sensor));
    }
    // Non-sensor cap still allowed via "*"
    assert_eq!(
        sensor_ledger.decide_for("world.info", true),
        Decision::Allow
    );

    // 6. grant_on_use=true for ungranted non-sensor cap -> AllowAndGrant, then durable Allow
    let mut gou_ledger = CapLedger::new(BTreeSet::new(), true);
    gou_ledger.set_allowed(set_of(&["world.info"]));
    assert!(!gou_ledger.is_granted("world.info"));
    assert_eq!(
        gou_ledger.decide_for("world.info", true),
        Decision::AllowAndGrant
    );
    assert!(gou_ledger.is_granted("world.info"));
    assert_eq!(gou_ledger.decide_for("world.info", true), Decision::Allow);

    // 7. grant_on_use=false for ungranted non-sensor cap -> cap_denied
    let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
    strict_ledger.set_allowed(set_of(&["world.info"]));
    assert_eq!(
        strict_ledger.decide_for("world.info", true),
        Decision::Deny(CapError::denied())
    );
}

#[test]
fn result_event_collapses_oversized_ok_and_err_while_subscription_refusal_does_not() -> Result<()> {
    let huge = "x".repeat(MAX_EVENT_BYTES + 128);

    let ok_oversized = result_event("req-ok", Ok(serde_json::json!({ "blob": huge })));
    let ok_val: serde_json::Value = serde_json::from_str(&ok_oversized)?;
    assert_eq!(
        ok_val,
        serde_json::json!({
            "cap": "result",
            "id": "req-ok",
            "ok": false,
            "error": "result_too_large"
        })
    );
    assert!(ok_val.get("reason").is_none());

    let err_oversized = result_event("req-err", Err(CapError::failed_with(huge.clone())));
    let err_val: serde_json::Value = serde_json::from_str(&err_oversized)?;
    assert_eq!(
        err_val,
        serde_json::json!({
            "cap": "result",
            "id": "req-err",
            "ok": false,
            "error": "result_too_large"
        })
    );
    assert!(err_val.get("reason").is_none());

    let sub_refused =
        subscription_refused_event("time.tick:500", &CapError::failed_with(huge.clone()));
    assert!(sub_refused.len() > MAX_EVENT_BYTES);
    let sub_val: serde_json::Value = serde_json::from_str(&sub_refused)?;
    assert_eq!(sub_val["cap"], "subscription");
    assert_eq!(sub_val["spec"], "time.tick:500");
    assert_eq!(sub_val["ok"], false);
    assert_eq!(sub_val["error"], "failed");
    assert_eq!(sub_val["reason"], huge);

    Ok(())
}

#[test]
fn all_seven_cap_error_wire_codes_and_loc_watch_revocation_match_section3() -> Result<()> {
    assert_eq!(CapError::denied().code(), "cap_denied");
    assert_eq!(CapError::unknown().code(), "unknown_cap");
    assert_eq!(CapError::bad_args().code(), "bad_args");
    assert_eq!(CapError::failed().code(), "failed");
    assert_eq!(CapError::actor_denied().code(), "actor_denied");
    assert_eq!(CapError::outside_ceiling().code(), "outside_ceiling");
    assert_eq!(CapError::result_too_large().code(), "result_too_large");

    let revoked: serde_json::Value = serde_json::from_str(&loc_watch_revocation_event())?;
    assert_eq!(
        revoked,
        serde_json::json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        })
    );

    Ok(())
}
