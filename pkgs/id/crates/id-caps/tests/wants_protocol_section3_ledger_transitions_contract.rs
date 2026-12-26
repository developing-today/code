//! Contract tests locking `WANTS_PROTOCOL.md` Section 3 ("Response Events and
//! Error Codes") `CapLedger` state transitions, `set_granted` / `set_allowed`
//! ceiling interactions, `is_granted` vs `effective` equivalence, and the
//! exhaustive `is_sensor_cap` partition across `catalog_names()`.
//!
//! Refs #2341, Refs #534, Refs #838, Refs #20792.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, UNKNOWN_CAP_USAGE_KEY, catalog_names,
    default_ceiling_names, is_sensor_cap,
};

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| String::from(*item)).collect()
}

#[test]
fn is_sensor_cap_partitions_full_catalog_and_unknown_loc_prefix_hits_step1_first() {
    let all_caps = catalog_names();
    let actual_sensors: BTreeSet<String> = all_caps
        .iter()
        .filter(|name| is_sensor_cap(name.as_str()))
        .cloned()
        .collect();
    let expected_sensors = string_set(&[
        "layout.inspect.background",
        "loc.position",
        "loc.watch",
        "speech.capture",
        "speech.transcribe",
    ]);
    assert_eq!(actual_sensors, expected_sensors);

    // Non-sensor speech and layout siblings must not be classified as sensors.
    assert!(!is_sensor_cap("speech.synthesize"));
    assert!(!is_sensor_cap("layout.self"));

    // An unknown `loc.*` name satisfies `is_sensor_cap` syntactically, yet
    // `CapLedger::decide_for` must still reject it at Step 1 (`unknown_cap`)
    // rather than Step 5 (`consent_required`), aggregating usage under `<unknown>`.
    assert!(is_sensor_cap("loc.future"));
    let mut ledger = CapLedger::new(string_set(&["*"]), true);
    assert_eq!(
        ledger.decide_for("loc.future", true),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
    assert!(!ledger.usage().contains_key("loc.future"));
}

#[test]
fn grant_on_use_transitions_allow_and_grant_to_allow_and_set_granted_preserves_usage() {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    assert!(ledger.grant_on_use());
    assert!(!ledger.is_granted("time.now"));

    // First use under `grant_on_use == true` mints a durable grant (`AllowAndGrant`).
    assert_eq!(ledger.decide("time.now"), Decision::AllowAndGrant);
    assert!(ledger.granted().contains("time.now"));
    assert!(ledger.is_granted("time.now"));
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 1,
            denied: 0,
        })
    );

    // Second use sees the durable grant and returns plain `Allow`.
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 2,
            denied: 0,
        })
    );

    // `set_granted` replaces grants (revoking `time.now`) without resetting `usage`.
    ledger.set_granted(BTreeSet::new());
    assert!(!ledger.granted().contains("time.now"));
    assert!(!ledger.is_granted("time.now"));
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 2,
            denied: 0,
        })
    );

    // Under a deny-policy ledger, `set_granted` toggles `Allow` <-> `Deny(denied)` directly.
    let mut deny_ledger = CapLedger::new(BTreeSet::new(), false);
    assert!(!deny_ledger.grant_on_use());
    assert_eq!(
        deny_ledger.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
    deny_ledger.set_granted(string_set(&["time.now"]));
    assert_eq!(deny_ledger.decide("time.now"), Decision::Allow);
    deny_ledger.set_granted(BTreeSet::new());
    assert_eq!(
        deny_ledger.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
    assert_eq!(
        deny_ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 1,
            denied: 2,
        })
    );
}

#[test]
fn ceiling_narrowing_preserves_durable_grants_and_is_granted_matches_effective() {
    let mut ledger = CapLedger::new(string_set(&["time.now", "loc.position"]), false);
    let mut wide_ceiling = default_ceiling_names();
    wide_ceiling.insert(String::from("loc.position"));
    ledger.set_allowed(wide_ceiling.clone());

    assert!(ledger.allowed().contains("time.now"));
    assert!(ledger.allowed().contains("loc.position"));
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    assert_eq!(ledger.decide("loc.position"), Decision::Allow);

    // Narrowing the ceiling to empty denies both as `outside_ceiling` without
    // erasing the durable grants stored in `granted()`.
    ledger.set_allowed(BTreeSet::new());
    assert!(ledger.granted().contains("time.now"));
    assert!(ledger.granted().contains("loc.position"));
    assert!(!ledger.is_granted("time.now"));
    assert!(!ledger.is_granted("loc.position"));
    assert!(ledger.effective().is_empty());
    assert_eq!(
        ledger.decide("time.now"),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.decide("loc.position"),
        Decision::Deny(CapError::outside_ceiling())
    );

    // Re-widening the ceiling restores `Allow` without needing to re-grant.
    ledger.set_allowed(wide_ceiling);
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    assert_eq!(ledger.decide("loc.position"), Decision::Allow);

    // Across the entire catalog, `is_granted(cap) == effective().contains(cap)`
    // holds for wildcard grants combined with explicit sensor grants.
    let mut wildcard_ledger = CapLedger::new(string_set(&["*", "loc.position"]), false);
    let mut custom_ceiling = default_ceiling_names();
    custom_ceiling.insert(String::from("loc.position"));
    custom_ceiling.insert(String::from("speech.capture"));
    wildcard_ledger.set_allowed(custom_ceiling);

    let effective = wildcard_ledger.effective();
    for cap in catalog_names() {
        assert_eq!(
            wildcard_ledger.is_granted(cap.as_str()),
            effective.contains(cap.as_str())
        );
    }
    assert!(wildcard_ledger.is_granted("loc.position"));
    assert!(!wildcard_ledger.is_granted("speech.capture"));
}
