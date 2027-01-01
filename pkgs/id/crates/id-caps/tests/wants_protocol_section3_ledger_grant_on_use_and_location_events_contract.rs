//! Contract tests locking `WANTS_PROTOCOL.md` Section 3 (Response Events and
//! Error Codes, lines 153–230) `CapLedger` grant-on-use transitions, effective
//! authority expansion, `LocationSource` wire strings, and `result_event`
//! exact `MAX_EVENT_BYTES` boundary against `id_caps::world_caps`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, MAX_EVENT_BYTES,
    loc_watch_reading_event, result_event,
};

#[test]
fn section3_cap_ledger_grant_on_use_and_denied_transitions() {
    // 1. With grant_on_use == true, first use of an allowed non-sensor cap returns
    //    AllowAndGrant, inserts into granted(), and subsequent use returns Allow.
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    let mut ceiling = BTreeSet::new();
    ceiling.insert(String::from("kv.get"));
    ceiling.insert(String::from("loc.watch"));
    ledger.set_allowed(ceiling);

    assert_eq!(ledger.decide("kv.get"), Decision::AllowAndGrant);
    assert!(ledger.granted().contains("kv.get"));
    assert_eq!(ledger.usage()["kv.get"].allowed, 1);
    assert_eq!(ledger.usage()["kv.get"].denied, 0);

    assert_eq!(ledger.decide("kv.get"), Decision::Allow);
    assert_eq!(ledger.usage()["kv.get"].allowed, 2);

    // Sensor cap never mints a durable grant even with grant_on_use == true.
    assert_eq!(
        ledger.decide("loc.watch"),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.watch"));
    assert_eq!(ledger.usage()["loc.watch"].denied, 1);

    // 2. With grant_on_use == false, ungranted allowed non-sensor cap returns Deny(denied()).
    let mut strict = CapLedger::new(BTreeSet::new(), false);
    let mut strict_ceiling = BTreeSet::new();
    strict_ceiling.insert(String::from("kv.get"));
    strict.set_allowed(strict_ceiling);

    assert_eq!(strict.decide("kv.get"), Decision::Deny(CapError::denied()));
    assert!(!strict.granted().contains("kv.get"));
    assert_eq!(strict.usage()["kv.get"].denied, 1);
}

#[test]
fn section3_cap_ledger_wildcard_effective_excludes_ungranted_sensor_caps() {
    let mut granted = BTreeSet::new();
    granted.insert(String::from("*"));
    let mut ledger = CapLedger::new(granted, false);

    let mut ceiling = BTreeSet::new();
    ceiling.insert(String::from("kv.get"));
    ceiling.insert(String::from("loc.watch"));
    ceiling.insert(String::from("speech.transcribe"));
    ledger.set_allowed(ceiling);

    let eff = ledger.effective();
    assert!(eff.contains("kv.get"));
    assert!(!eff.contains("loc.watch"));
    assert!(!eff.contains("speech.transcribe"));

    // Explicitly granting a sensor cap includes it in effective() and allows decide().
    let mut explicit = BTreeSet::new();
    explicit.insert(String::from("*"));
    explicit.insert(String::from("loc.watch"));
    ledger.set_granted(explicit);

    let eff_after = ledger.effective();
    assert!(eff_after.contains("kv.get"));
    assert!(eff_after.contains("loc.watch"));
    assert!(!eff_after.contains("speech.transcribe"));
    assert_eq!(ledger.decide("loc.watch"), Decision::Allow);
}

#[test]
fn section3_all_four_location_sources_and_result_event_exact_limit()
-> Result<(), Box<dyn std::error::Error>> {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire) in sources {
        assert_eq!(source.as_str(), wire);
        let reading = LocationReading {
            lat: 44.58,
            lon: -91.22,
            accuracy_m: 15.0,
            fix_age_ms: 100,
            source,
        };
        let parsed: serde_json::Value = serde_json::from_str(&loc_watch_reading_event(&reading))?;
        assert_eq!(parsed["cap"], "loc.watch");
        assert_eq!(parsed["source"], wire);
    }

    // Exact MAX_EVENT_BYTES passes; MAX_EVENT_BYTES + 1 collapses to result_too_large.
    let empty_raw = result_event("id", Ok(serde_json::json!("")));
    let overhead = empty_raw.len();
    let exact_pad = "a".repeat(MAX_EVENT_BYTES - overhead);
    let exact_raw = result_event("id", Ok(serde_json::json!(exact_pad)));
    assert_eq!(exact_raw.len(), MAX_EVENT_BYTES);
    let exact_val: serde_json::Value = serde_json::from_str(&exact_raw)?;
    assert_eq!(exact_val["ok"], true);

    let over_pad = "a".repeat(MAX_EVENT_BYTES - overhead + 1);
    let over_raw = result_event("id", Ok(serde_json::json!(over_pad)));
    let over_val: serde_json::Value = serde_json::from_str(&over_raw)?;
    assert_eq!(over_val["ok"], false);
    assert_eq!(over_val["error"], "result_too_large");
    assert!(over_val.get("reason").is_none());
    Ok(())
}
