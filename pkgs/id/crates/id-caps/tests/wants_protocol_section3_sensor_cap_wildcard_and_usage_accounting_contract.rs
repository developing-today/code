//! Contract tests for `WANTS_PROTOCOL.md` Section 3 ("Response Events and Error Codes")
//! covering `is_sensor_cap`, `CapLedger::set_allowed` filtering of unknown/wildcard names,
//! wildcard `"*"` + `grant_on_use` sensor consent refusal (`CapError::consent_required()`),
//! 7-step `decide_for` precedence, and `UNKNOWN_CAP_USAGE_KEY` usage accounting.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, UNKNOWN_CAP_USAGE_KEY, is_sensor_cap,
};

#[test]
fn is_sensor_cap_matches_exactly_section3_sensor_families() {
    for sensor in [
        "loc.position",
        "loc.watch",
        "loc.future_probe",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert!(
            is_sensor_cap(sensor),
            "expected {sensor} to be a sensor cap"
        );
    }

    for non_sensor in [
        "speech.synthesize",
        "layout.self",
        "layout.inspect.page",
        "layout.inspect.pages",
        "time.now",
        "chat.say",
        "http.fetch",
        "*",
    ] {
        assert!(
            !is_sensor_cap(non_sensor),
            "expected {non_sensor} not to be a sensor cap"
        );
    }
}

#[test]
fn set_allowed_drops_unknown_names_including_wildcard_and_enforces_sensor_consent() {
    let mut granted = BTreeSet::new();
    granted.insert(String::from("*"));
    let mut ledger = CapLedger::new(granted, true);

    let allowed: BTreeSet<String> = [
        "chat.say",
        "loc.position",
        "speech.transcribe",
        "*",
        "bogus.unknown",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    ledger.set_allowed(allowed);

    assert!(ledger.allowed().contains("chat.say"));
    assert!(ledger.allowed().contains("loc.position"));
    assert!(ledger.allowed().contains("speech.transcribe"));
    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("bogus.unknown"));

    assert!(ledger.is_granted("chat.say"));
    assert!(!ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("speech.transcribe"));

    assert_eq!(ledger.decide("chat.say"), Decision::Allow);
    assert_eq!(
        ledger.decide("loc.position"),
        Decision::Deny(CapError::consent_required())
    );
    assert_eq!(
        ledger.decide("speech.transcribe"),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("speech.transcribe"));
}

#[test]
fn decide_for_enforces_unknown_ceiling_actor_and_grant_on_use_precedence_with_usage() {
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");

    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    let allowed: BTreeSet<String> = ["chat.say"].into_iter().map(String::from).collect();
    ledger.set_allowed(allowed);

    assert_eq!(
        ledger.decide_for("no.such.cap", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("another.unknown", true),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.is_granted("chat.say"));

    assert_eq!(ledger.decide_for("chat.say", true), Decision::AllowAndGrant);
    assert!(ledger.is_granted("chat.say"));
    assert_eq!(ledger.decide_for("chat.say", true), Decision::Allow);

    let usage = ledger.usage();
    assert_eq!(
        usage.get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );
    assert_eq!(
        usage.get("time.now"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
    assert_eq!(
        usage.get("chat.say"),
        Some(&CapUsage {
            allowed: 2,
            denied: 1,
        })
    );
}
