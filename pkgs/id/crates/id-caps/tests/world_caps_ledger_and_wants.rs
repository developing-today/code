#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, PROVIDER_REGISTRY,
    Subscription, catalog_names, default_ceiling_names, is_known, parse_loc_watch_interval_ms,
    result_event, subscription_refused_event, validate_blob_hash, validate_ceiling_names,
    validate_grant_names, validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};

#[test]
fn catalog_and_name_validators_accept_known_and_reject_unknown() {
    let names = catalog_names();
    assert!(!names.is_empty());
    let first = names.iter().next().unwrap().clone();
    assert!(is_known(&first));
    assert!(!is_known("definitely.not.a.cap"));

    let ceiling = default_ceiling_names();
    assert!(ceiling.is_subset(&names));
    assert_eq!(PROVIDER_REGISTRY.catalog_names(), names);

    validate_grant_names(&[first.clone()]).unwrap();
    validate_ceiling_names(&[first]).unwrap();
    assert!(validate_grant_names(&["no.such.cap".to_owned()]).is_err());
}

#[test]
fn cap_ledger_decisions_and_grant_on_use_accounting() {
    let cap = default_ceiling_names().into_iter().next().unwrap();
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    ledger.set_allowed(BTreeSet::from([cap.clone()]));
    assert!(!ledger.is_granted(&cap));

    assert_eq!(ledger.decide(&cap), Decision::AllowAndGrant);
    assert!(ledger.is_granted(&cap));
    assert_eq!(ledger.decide(&cap), Decision::Allow);
    assert_eq!(ledger.usage().get(&cap).unwrap().allowed, 2);

    assert!(matches!(ledger.decide_for(&cap, false), Decision::Deny(_)));
    assert_eq!(ledger.usage().get(&cap).unwrap().denied, 1);
    assert!(ledger.effective().contains(&cap));
}

#[test]
fn subscription_location_and_identifier_validators() {
    let sub = Subscription::parse("players");
    assert_eq!(sub, Subscription::Players);
    assert_eq!(sub.spec(), "players");
    assert!(!sub.cap().is_empty());

    assert!(parse_loc_watch_interval_ms("loc.watch:5000").is_ok());
    assert!(parse_loc_watch_interval_ms("loc.watch:10").is_err());

    let reading = LocationReading {
        lat: 44.5,
        lon: -91.2,
        accuracy_m: 15.0,
        fix_age_ms: 100,
        source: LocationSource::Gnss,
    };
    reading.validate().unwrap();
    // Production refuses when accuracy_m exceeds the ceiling
    // (precision_ceiling): a 15 m reading is beyond a 10 m ceiling
    // and within a 50 m one.
    assert!(reading.refuse_beyond_ceiling(10.0).is_err());
    reading.refuse_beyond_ceiling(50.0).unwrap();
    assert!(reading.to_json().is_object());

    validate_schedule_id("daily-tick").unwrap();
    validate_schedule_recurrence(Some(1_000), Some(5)).unwrap();
    validate_kv_key("scores/player-1").unwrap();
    assert!(validate_blob_hash("not-a-hash").is_err());

    let ev = result_event("req-1", Err(CapError::denied()));
    assert!(ev.contains("req-1"));
    let ref_ev = subscription_refused_event("players", &CapError::denied());
    assert!(ref_ev.contains("players"));
}
