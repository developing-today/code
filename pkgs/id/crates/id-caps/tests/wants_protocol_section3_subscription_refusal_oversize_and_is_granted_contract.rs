//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3 (`Response Events and Error Codes`):
//! - `result_event` exact `MAX_EVENT_BYTES` boundary for both `Ok` and `Err` (omitting `reason` on overflow)
//! - `subscription_refused_event` has no `MAX_EVENT_BYTES` fallback even with oversized advisory `reason`
//! - `CapLedger::is_granted`, `set_allowed` filtering, `decide` delegation, and `grant_on_use` durability
//! - `loc_watch_reading_event` across all `LocationSource` variants and `loc_watch_revocation_event` wire shape

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, MAX_EVENT_BYTES, is_sensor_cap,
    loc_watch_reading_event, loc_watch_revocation_event, result_event, subscription_refused_event,
};
use serde_json::{Value, json};

#[test]
fn result_event_enforces_exact_max_event_bytes_boundary_for_ok_and_err() {
    let empty_ok = result_event("r1", Ok(json!("")));
    let exact_ok_pad = MAX_EVENT_BYTES - empty_ok.len();
    let at_limit_ok = result_event("r1", Ok(json!("a".repeat(exact_ok_pad))));
    assert_eq!(at_limit_ok.len(), MAX_EVENT_BYTES);
    let parsed_ok: Value = serde_json::from_str(&at_limit_ok).expect("valid JSON");
    assert_eq!(parsed_ok["cap"], "result");
    assert_eq!(parsed_ok["id"], "r1");
    assert_eq!(parsed_ok["ok"], true);

    let over_limit_ok = result_event("r1", Ok(json!("a".repeat(exact_ok_pad + 1))));
    let parsed_over_ok: Value = serde_json::from_str(&over_limit_ok).expect("valid JSON");
    assert_eq!(
        parsed_over_ok,
        json!({"cap": "result", "id": "r1", "ok": false, "error": "result_too_large"})
    );
    assert!(parsed_over_ok.get("reason").is_none());

    let empty_err = result_event("r2", Err(CapError::failed_with("")));
    let exact_err_pad = MAX_EVENT_BYTES - empty_err.len();
    let at_limit_err = result_event("r2", Err(CapError::failed_with("b".repeat(exact_err_pad))));
    assert_eq!(at_limit_err.len(), MAX_EVENT_BYTES);
    let parsed_err: Value = serde_json::from_str(&at_limit_err).expect("valid JSON");
    assert_eq!(parsed_err["ok"], false);
    assert_eq!(parsed_err["error"], "failed");
    assert!(parsed_err["reason"].is_string());

    let over_limit_err = result_event(
        "r2",
        Err(CapError::failed_with("b".repeat(exact_err_pad + 1))),
    );
    let parsed_over_err: Value = serde_json::from_str(&over_limit_err).expect("valid JSON");
    assert_eq!(
        parsed_over_err,
        json!({"cap": "result", "id": "r2", "ok": false, "error": "result_too_large"})
    );
    assert!(parsed_over_err.get("reason").is_none());
}

#[test]
fn subscription_refused_event_does_not_apply_max_event_bytes_fallback() {
    let huge_reason = "x".repeat(MAX_EVENT_BYTES + 1024);
    let raw = subscription_refused_event("time.tick:1000", &CapError::denied_with(huge_reason));
    assert!(raw.len() > MAX_EVENT_BYTES);

    let parsed: Value = serde_json::from_str(&raw).expect("valid JSON");
    assert_eq!(parsed["cap"], "subscription");
    assert_eq!(parsed["spec"], "time.tick:1000");
    assert_eq!(parsed["ok"], false);
    assert_eq!(parsed["error"], "cap_denied");
    assert_eq!(
        parsed["reason"].as_str().map(str::len),
        Some(MAX_EVENT_BYTES + 1024)
    );

    let no_reason_raw = subscription_refused_event("loc.watch:5000", &CapError::denied());
    let parsed_no_reason: Value = serde_json::from_str(&no_reason_raw).expect("valid JSON");
    assert_eq!(
        parsed_no_reason,
        json!({"cap": "subscription", "spec": "loc.watch:5000", "ok": false, "error": "cap_denied"})
    );
    assert!(parsed_no_reason.get("reason").is_none());
}

#[test]
fn ledger_is_granted_set_allowed_filtering_and_grant_on_use_durability() {
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), true);
    ledger.set_allowed(BTreeSet::from([
        "*".to_owned(),
        "not.a.real.cap".to_owned(),
        "chat.say".to_owned(),
        "loc.watch".to_owned(),
        "speech.capture".to_owned(),
    ]));

    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("not.a.real.cap"));
    assert!(ledger.allowed().contains("chat.say"));
    assert!(ledger.allowed().contains("loc.watch"));

    assert!(ledger.is_granted("chat.say"));
    assert!(is_sensor_cap("loc.watch"));
    assert!(is_sensor_cap("speech.capture"));
    assert!(!ledger.is_granted("loc.watch"));
    assert!(!ledger.is_granted("speech.capture"));
    assert!(ledger.effective().contains("chat.say"));
    assert!(!ledger.effective().contains("loc.watch"));

    assert_eq!(
        ledger.decide("loc.watch"),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.watch"));

    let mut gou = CapLedger::new(BTreeSet::new(), true);
    gou.set_allowed(BTreeSet::from([
        "chat.say".to_owned(),
        "speech.transcribe".to_owned(),
    ]));
    assert!(!gou.is_granted("chat.say"));
    assert_eq!(gou.decide("chat.say"), Decision::AllowAndGrant);
    assert!(gou.granted().contains("chat.say"));
    assert!(gou.is_granted("chat.say"));
    assert_eq!(gou.decide("chat.say"), Decision::Allow);

    assert_eq!(
        gou.decide("speech.transcribe"),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!gou.granted().contains("speech.transcribe"));
}

#[test]
fn loc_watch_reading_and_revocation_events_match_section3_wire_shapes() {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];

    for (source, expected_wire) in sources {
        let reading = LocationReading {
            lat: 44.5764,
            lon: -91.2249,
            accuracy_m: 12.5,
            fix_age_ms: 250,
            source,
        };
        let raw = loc_watch_reading_event(&reading);
        let parsed: Value = serde_json::from_str(&raw).expect("valid JSON");
        assert_eq!(parsed["cap"], "loc.watch");
        assert_eq!(parsed["lat"], 44.5764);
        assert_eq!(parsed["lon"], -91.2249);
        assert_eq!(parsed["accuracy_m"], 12.5);
        assert_eq!(parsed["fix_age_ms"], 250);
        assert_eq!(parsed["source"], expected_wire);
    }

    let revoked: Value =
        serde_json::from_str(&loc_watch_revocation_event()).expect("valid revocation JSON");
    assert_eq!(
        revoked,
        json!({"cap": "loc.watch", "event": "revoked", "reason": "consent_withdrawn"})
    );
}
