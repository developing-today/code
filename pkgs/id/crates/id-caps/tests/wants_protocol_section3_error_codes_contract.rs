//! Contract tests locking `WANTS_PROTOCOL.md` `## 3. Response Events and Error Codes`
//! against `id_caps::world_caps` (`pkgs/id/crates/id-caps/src/world_caps.rs`):
//!
//! - All 7 stable `CapErrorCode` wire values.
//! - All 7 standardized `CapError` advisory-reason constructors.
//! - `result_event` (success, failure, optional advisory `"reason"`, and
//!   `MAX_EVENT_BYTES` `result_too_large` replacement).
//! - `subscription_refused_event` wire JSON.
//! - `loc_watch_reading_event` and `loc_watch_revocation_event` wire JSON.
//! - All 7 precedence rules of `CapLedger::decide_for(cap, actor_permits)`.
//!
//! Refs #534, #838, #20792.

use std::collections::BTreeSet;
use std::fmt::Debug;

use id_caps::world_caps::{
    CapError, CapErrorCode, CapLedger, Decision, LocationReading, LocationSource, MAX_EVENT_BYTES,
    UNKNOWN_CAP_USAGE_KEY, is_sensor_cap, loc_watch_reading_event, loc_watch_revocation_event,
    result_event, subscription_refused_event,
};
use serde_json::{Value, json};

fn check_eq<T: PartialEq + Debug>(actual: &T, expected: &T, context: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn check_true(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn parse_json(raw: &str, context: &str) -> Result<Value, String> {
    serde_json::from_str(raw).map_err(|err| format!("{context}: invalid JSON: {err}"))
}

#[test]
fn all_seven_cap_error_codes_and_constructors_match_section_3() -> Result<(), String> {
    let cases = [
        (CapError::denied(), CapErrorCode::Denied, "cap_denied"),
        (CapError::unknown(), CapErrorCode::Unknown, "unknown_cap"),
        (CapError::bad_args(), CapErrorCode::BadArgs, "bad_args"),
        (CapError::failed(), CapErrorCode::Failed, "failed"),
        (
            CapError::actor_denied(),
            CapErrorCode::ActorDenied,
            "actor_denied",
        ),
        (
            CapError::outside_ceiling(),
            CapErrorCode::OutsideCeiling,
            "outside_ceiling",
        ),
        (
            CapError::result_too_large(),
            CapErrorCode::ResultTooLarge,
            "result_too_large",
        ),
    ];

    for (err, expected_variant, expected_wire) in cases {
        check_eq(&err.code(), &expected_wire, "CapError::code()")?;
        check_eq(&err.reason(), &None, "bare CapError::reason() must be None")?;
        let variant_wire = match expected_variant {
            CapErrorCode::Denied => "cap_denied",
            CapErrorCode::Unknown => "unknown_cap",
            CapErrorCode::BadArgs => "bad_args",
            CapErrorCode::Failed => "failed",
            CapErrorCode::ActorDenied => "actor_denied",
            CapErrorCode::OutsideCeiling => "outside_ceiling",
            CapErrorCode::ResultTooLarge => "result_too_large",
        };
        check_eq(&err.code(), &variant_wire, "CapErrorCode variant wire code")?;
    }

    let advisory_cases = [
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

    for (err, expected_code, expected_reason) in advisory_cases {
        check_eq(&err.code(), &expected_code, "standardized advisory code")?;
        check_eq(
            &err.reason().map(String::as_str),
            &Some(expected_reason),
            "standardized advisory reason",
        )?;
    }
    Ok(())
}

#[test]
fn result_and_subscription_and_loc_watch_events_match_section_3_wire_format() -> Result<(), String> {
    let ok_val = parse_json(&result_event("r1", Ok(json!(42))), "ok result_event")?;
    check_eq(
        &ok_val,
        &json!({"cap": "result", "id": "r1", "ok": true, "value": 42}),
        "success result_event wire JSON",
    )?;

    let err_val = parse_json(
        &result_event("r2", Err(CapError::denied())),
        "bare error result_event",
    )?;
    check_eq(
        &err_val,
        &json!({"cap": "result", "id": "r2", "ok": false, "error": "cap_denied"}),
        "bare error result_event omits reason",
    )?;

    let reason_val = parse_json(
        &result_event("r3", Err(CapError::consent_required())),
        "advisory reason result_event",
    )?;
    check_eq(
        &reason_val,
        &json!({
            "cap": "result",
            "id": "r3",
            "ok": false,
            "error": "cap_denied",
            "reason": "consent_required"
        }),
        "advisory reason result_event includes reason",
    )?;

    let huge = "x".repeat(MAX_EVENT_BYTES + 1);
    let oversized = parse_json(
        &result_event("r4", Ok(json!(huge))),
        "oversized result_event",
    )?;
    check_eq(
        &oversized,
        &json!({"cap": "result", "id": "r4", "ok": false, "error": "result_too_large"}),
        "oversized result_event replaced with result_too_large",
    )?;

    let sub_refused = parse_json(
        &subscription_refused_event("loc.watch:5000", &CapError::consent_required()),
        "subscription_refused_event",
    )?;
    check_eq(
        &sub_refused,
        &json!({
            "cap": "subscription",
            "spec": "loc.watch:5000",
            "ok": false,
            "error": "cap_denied",
            "reason": "consent_required"
        }),
        "subscription_refused_event wire JSON",
    )?;

    let reading = LocationReading {
        lat: 44.5819,
        lon: -91.2249,
        accuracy_m: 12.5,
        fix_age_ms: 250,
        source: LocationSource::Gnss,
    };
    let loc_ev = parse_json(
        &loc_watch_reading_event(&reading),
        "loc_watch_reading_event",
    )?;
    check_eq(
        &loc_ev.get("cap"),
        &Some(&json!("loc.watch")),
        "loc_watch_reading_event cap field",
    )?;
    check_eq(
        &loc_ev.get("source"),
        &Some(&json!("gnss")),
        "loc_watch_reading_event source field",
    )?;
    check_eq(
        &loc_ev.get("fix_age_ms"),
        &Some(&json!(250)),
        "loc_watch_reading_event fix_age_ms field",
    )?;

    let revoked = parse_json(&loc_watch_revocation_event(), "loc_watch_revocation_event")?;
    check_eq(
        &revoked,
        &json!({"cap": "loc.watch", "event": "revoked", "reason": "consent_withdrawn"}),
        "loc_watch_revocation_event wire JSON",
    )?;
    Ok(())
}

#[test]
fn cap_ledger_decide_for_enforces_seven_step_precedence() -> Result<(), String> {
    let mut granted = BTreeSet::new();
    granted.insert("*".to_owned());
    let mut ledger = CapLedger::new(granted, true);
    let mut allowed = BTreeSet::new();
    allowed.insert("time.now".to_owned());
    allowed.insert("loc.watch".to_owned());
    ledger.set_allowed(allowed);

    // 1. Unknown capability -> Deny(unknown) bucketed under UNKNOWN_CAP_USAGE_KEY
    check_eq(
        &ledger.decide_for("not.a.real.cap", false),
        &Decision::Deny(CapError::unknown()),
        "step 1: unknown cap beats actor_permits=false and ceiling",
    )?;
    check_true(
        ledger.usage().contains_key(UNKNOWN_CAP_USAGE_KEY),
        "step 1: unknown cap usage recorded under UNKNOWN_CAP_USAGE_KEY",
    )?;

    // 2. Outside server/world ceiling -> Deny(outside_ceiling)
    check_eq(
        &ledger.decide_for("chat.say", false),
        &Decision::Deny(CapError::outside_ceiling()),
        "step 2: outside ceiling beats actor_permits=false and wildcard grant",
    )?;

    // 3. Acting participant lacks scope -> Deny(actor_denied)
    check_eq(
        &ledger.decide_for("time.now", false),
        &Decision::Deny(CapError::actor_denied()),
        "step 3: actor_permits=false returns actor_denied",
    )?;

    // 4. Wildcard grant allows non-sensor cap
    check_eq(
        &ledger.decide_for("time.now", true),
        &Decision::Allow,
        "step 4: wildcard grant allows non-sensor cap",
    )?;

    // 5. Ungranted sensor cap -> Deny(consent_required), even with wildcard + grant_on_use
    check_true(is_sensor_cap("loc.watch"), "loc.watch is a sensor cap")?;
    check_true(
        is_sensor_cap("speech.transcribe")
            && is_sensor_cap("speech.capture")
            && is_sensor_cap("layout.inspect.background"),
        "all documented sensor caps match is_sensor_cap",
    )?;
    check_eq(
        &ledger.decide_for("loc.watch", true),
        &Decision::Deny(CapError::consent_required()),
        "step 5: sensor cap never granted by wildcard or grant_on_use",
    )?;

    // 6. grant_on_use=true -> AllowAndGrant for non-sensor cap
    let mut gou_ledger = CapLedger::new(BTreeSet::new(), true);
    let mut gou_allowed = BTreeSet::new();
    gou_allowed.insert("time.now".to_owned());
    gou_ledger.set_allowed(gou_allowed);
    check_eq(
        &gou_ledger.decide_for("time.now", true),
        &Decision::AllowAndGrant,
        "step 6: grant_on_use returns AllowAndGrant",
    )?;
    check_true(
        gou_ledger.is_granted("time.now"),
        "step 6: AllowAndGrant inserts cap into granted",
    )?;

    // 7. Otherwise -> Deny(denied)
    let mut deny_ledger = CapLedger::new(BTreeSet::new(), false);
    let mut deny_allowed = BTreeSet::new();
    deny_allowed.insert("time.now".to_owned());
    deny_ledger.set_allowed(deny_allowed);
    check_eq(
        &deny_ledger.decide_for("time.now", true),
        &Decision::Deny(CapError::denied()),
        "step 7: ungranted cap without grant_on_use returns denied",
    )?;
    Ok(())
}
