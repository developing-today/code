//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3 (lines 233-252):
//! `CapLedger::set_allowed` filtering, `is_sensor_cap` wildcard and
//! `grant_on_use` immunity, `UNKNOWN_CAP_USAGE_KEY` aggregation, and the full
//! 7-step `CapLedger::decide_for(cap, actor_permits)` precedence order.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, UNKNOWN_CAP_USAGE_KEY, is_known, is_sensor_cap,
};

#[test]
fn set_allowed_drops_wildcard_and_unknown_names() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    let mut raw_ceiling = BTreeSet::new();
    raw_ceiling.insert(String::from("*"));
    raw_ceiling.insert(String::from("unknown.future.cap"));
    raw_ceiling.insert(String::from("time.now"));
    raw_ceiling.insert(String::from("loc.position"));
    ledger.set_allowed(raw_ceiling);

    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("unknown.future.cap"));
    assert!(ledger.allowed().contains("time.now"));
    assert!(ledger.allowed().contains("loc.position"));
    assert_eq!(ledger.allowed().len(), 2);
}

#[test]
fn sensor_caps_are_immune_to_wildcard_and_grant_on_use() {
    let sensor_caps = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    for cap in sensor_caps {
        assert!(is_sensor_cap(cap));
        assert!(is_known(cap));
    }
    for non_sensor in ["time.now", "kv.get", "http.fetch"] {
        assert!(!is_sensor_cap(non_sensor));
        assert!(is_known(non_sensor));
    }

    let mut granted = BTreeSet::new();
    granted.insert(String::from("*"));
    let mut ledger = CapLedger::new(granted, true);
    let mut ceiling = BTreeSet::new();
    ceiling.insert(String::from("time.now"));
    for cap in sensor_caps {
        ceiling.insert(String::from(cap));
    }
    ledger.set_allowed(ceiling);

    // Wildcard reaches non-sensor allowed cap.
    assert!(ledger.is_granted("time.now"));
    assert!(ledger.effective().contains("time.now"));
    assert_eq!(ledger.decide("time.now"), Decision::Allow);

    // Neither `*` nor `grant_on_use` reaches or mints a grant for any sensor cap.
    for cap in sensor_caps {
        assert!(!ledger.is_granted(cap));
        assert!(!ledger.effective().contains(cap));
        assert_eq!(
            ledger.decide(cap),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(cap));
    }

    // Explicit grant of a sensor cap (within ceiling) succeeds.
    let mut explicit = ledger.granted().clone();
    explicit.insert(String::from("loc.position"));
    ledger.set_granted(explicit);
    assert!(ledger.is_granted("loc.position"));
    assert!(ledger.effective().contains("loc.position"));
    assert_eq!(ledger.decide("loc.position"), Decision::Allow);
    // Actor scope still takes precedence over explicit sensor grant.
    assert_eq!(
        ledger.decide_for("loc.position", false),
        Decision::Deny(CapError::actor_denied())
    );
}

#[test]
fn seven_step_decide_for_precedence_and_unknown_usage_bucket() {
    let mut granted = BTreeSet::new();
    granted.insert(String::from("time.now"));
    granted.insert(String::from("kv.get"));

    let mut ledger = CapLedger::new(granted, true);
    let mut allowed = BTreeSet::new();
    allowed.insert(String::from("time.now"));
    allowed.insert(String::from("kv.set"));
    allowed.insert(String::from("loc.watch"));
    ledger.set_allowed(allowed);

    // Step 1: Unknown capability aggregates under UNKNOWN_CAP_USAGE_KEY ("<unknown>").
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(
        ledger.decide_for("guest.invented.a", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("guest.invented.b", true),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger
            .usage()
            .get(UNKNOWN_CAP_USAGE_KEY)
            .map(|u| (u.allowed, u.denied)),
        Some((0, 2))
    );
    assert!(ledger.usage().get("guest.invented.a").is_none());
    assert!(ledger.usage().get("guest.invented.b").is_none());

    // Step 2: Outside ceiling beats actor_denied and explicit grant.
    assert_eq!(
        ledger.decide_for("kv.get", false),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.usage().get("kv.get").map(|u| (u.allowed, u.denied)),
        Some((0, 1))
    );

    // Step 3: !actor_permits beats explicit grant and grant_on_use.
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(
        ledger.decide_for("kv.set", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("kv.set"));

    // Step 4: Explicitly granted & allowed with actor_permits=true -> Allow.
    assert_eq!(ledger.decide_for("time.now", true), Decision::Allow);
    assert_eq!(
        ledger
            .usage()
            .get("time.now")
            .map(|u| (u.allowed, u.denied)),
        Some((1, 1))
    );

    // Step 5: Ungranted sensor cap beats grant_on_use.
    assert_eq!(
        ledger.decide_for("loc.watch", true),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.watch"));

    // Step 6: grant_on_use=true on non-sensor cap -> AllowAndGrant, then durable Allow.
    assert_eq!(ledger.decide_for("kv.set", true), Decision::AllowAndGrant);
    assert!(ledger.granted().contains("kv.set"));
    assert_eq!(ledger.decide_for("kv.set", true), Decision::Allow);
    assert_eq!(
        ledger.usage().get("kv.set").map(|u| (u.allowed, u.denied)),
        Some((2, 1))
    );

    // Step 7: grant_on_use=false on ungranted allowed non-sensor cap -> Deny(denied).
    let mut strict = CapLedger::new(BTreeSet::new(), false);
    let mut strict_allowed = BTreeSet::new();
    strict_allowed.insert(String::from("kv.set"));
    strict.set_allowed(strict_allowed);
    assert_eq!(
        strict.decide_for("kv.set", true),
        Decision::Deny(CapError::denied())
    );
    assert!(!strict.granted().contains("kv.set"));
}
