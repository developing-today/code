//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`Response Events and Error Codes`):
//! `CapLedger::set_allowed` filtering, `grant_on_use` durable grant minting vs.
//! actor-denial and sensor-cap immunity, and `CapLedger::usage` accounting.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, UNKNOWN_CAP_USAGE_KEY, is_sensor_cap,
};

#[test]
fn set_allowed_drops_unknown_names_and_wildcard() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    ledger.set_allowed(
        [
            String::from("*"),
            String::from("time.now"),
            String::from("loc.position"),
            String::from("not.a.real.cap"),
        ]
        .into_iter()
        .collect(),
    );

    assert!(ledger.allowed().contains("time.now"));
    assert!(ledger.allowed().contains("loc.position"));
    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("not.a.real.cap"));
}

#[test]
fn grant_on_use_mints_durable_non_sensor_grant_but_never_on_actor_denial_or_sensor_cap() {
    let allowed: BTreeSet<String> = [
        String::from("time.now"),
        String::from("loc.position"),
        String::from("speech.capture"),
    ]
    .into_iter()
    .collect();

    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    assert!(ledger.grant_on_use());
    ledger.set_allowed(allowed.clone());

    // Refused actor never mints a durable grant even with grant_on_use == true.
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("time.now"));
    assert_eq!(
        ledger.usage().get("time.now").copied(),
        Some(CapUsage {
            allowed: 0,
            denied: 1
        })
    );

    // First permitted use mints a durable grant; subsequent use returns Allow.
    assert_eq!(ledger.decide("time.now"), Decision::AllowAndGrant);
    assert!(ledger.granted().contains("time.now"));
    assert!(ledger.is_granted("time.now"));
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    assert_eq!(
        ledger.usage().get("time.now").copied(),
        Some(CapUsage {
            allowed: 2,
            denied: 1
        })
    );

    // Sensor caps never receive a durable grant from either `*` or grant_on_use.
    ledger.set_granted([String::from("*")].into_iter().collect());
    assert!(is_sensor_cap("loc.position"));
    assert!(is_sensor_cap("speech.capture"));
    assert!(!ledger.is_granted("loc.position"));
    assert_eq!(
        ledger.decide("loc.position"),
        Decision::Deny(CapError::consent_required())
    );
    assert_eq!(
        ledger.decide("speech.capture"),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.position"));
    assert!(!ledger.granted().contains("speech.capture"));

    // Explicit grant enables the sensor cap when within the allowed ceiling.
    ledger.set_granted([String::from("loc.position")].into_iter().collect());
    assert!(ledger.is_granted("loc.position"));
    assert_eq!(ledger.decide("loc.position"), Decision::Allow);
    assert_eq!(
        ledger.usage().get("loc.position").copied(),
        Some(CapUsage {
            allowed: 1,
            denied: 1
        })
    );
}

#[test]
fn unknown_capabilities_aggregate_under_unknown_usage_bucket_and_denied_when_grant_on_use_false() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    ledger.set_allowed([String::from("time.now")].into_iter().collect());

    assert_eq!(
        ledger.decide("bogus.one"),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("bogus.two", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY).copied(),
        Some(CapUsage {
            allowed: 0,
            denied: 2
        })
    );
    assert!(!ledger.usage().contains_key("bogus.one"));
    assert!(!ledger.usage().contains_key("bogus.two"));

    // Known, allowed, actor-permitted, ungranted non-sensor cap with grant_on_use == false -> denied.
    assert_eq!(
        ledger.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
    // Known cap outside allowed ceiling -> outside_ceiling.
    assert_eq!(
        ledger.decide("loc.position"),
        Decision::Deny(CapError::outside_ceiling())
    );
}
