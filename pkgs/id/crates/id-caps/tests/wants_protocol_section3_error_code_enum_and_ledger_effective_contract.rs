//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`## 3. Response Events and Error Codes`):
//! all 7 `CapError` wire codes, parameterized `*_with` advisory constructors,
//! `is_sensor_cap` predicate boundaries, and `CapLedger::set_allowed`/`effective`/`is_granted`
//! invariants under wildcard and explicit sensor grants.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, catalog_names, is_sensor_cap, subscription_refused_event,
};

#[test]
fn all_seven_cap_error_wire_codes_and_parameterized_reasons() {
    let bare = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    for (err, expected_code) in bare {
        assert_eq!(err.code(), expected_code);
        assert!(err.reason().is_none());

        let wire = subscription_refused_event("players", &err);
        let parsed = serde_json::from_str::<serde_json::Value>(&wire);
        assert!(parsed.is_ok());
        if let Ok(val) = parsed {
            assert_eq!(val["cap"], "subscription");
            assert_eq!(val["spec"], "players");
            assert_eq!(val["ok"], false);
            assert_eq!(val["error"], expected_code);
            assert!(val.get("reason").is_none());
        }
    }

    let parameterized = [
        (CapError::denied_with("r_denied"), "cap_denied", "r_denied"),
        (
            CapError::unknown_with("r_unknown"),
            "unknown_cap",
            "r_unknown",
        ),
        (CapError::bad_args_with("r_args"), "bad_args", "r_args"),
        (CapError::failed_with("r_failed"), "failed", "r_failed"),
        (
            CapError::actor_denied_with("restarted"),
            "actor_denied",
            "restarted",
        ),
        (
            CapError::outside_ceiling_with("r_ceiling"),
            "outside_ceiling",
            "r_ceiling",
        ),
    ];
    for (err, expected_code, expected_reason) in parameterized {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
    }
}

#[test]
fn is_sensor_cap_predicate_exact_membership() {
    for sensor in [
        "loc.position",
        "loc.watch",
        "loc.custom",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert!(is_sensor_cap(sensor), "expected sensor cap: {sensor}");
    }

    for non_sensor in [
        "speech.synthesize",
        "layout.self",
        "layout.inspect.page",
        "layout.inspect.pages",
        "chat.say",
        "http.fetch",
        "client.file.read",
    ] {
        assert!(
            !is_sensor_cap(non_sensor),
            "expected non-sensor cap: {non_sensor}"
        );
    }
}

#[test]
fn ledger_set_allowed_drops_unknowns_and_effective_isolates_sensors() {
    let mut granted = BTreeSet::new();
    granted.insert("*".to_owned());
    let mut ledger = CapLedger::new(granted, false);

    let mut ceiling = BTreeSet::new();
    ceiling.insert("chat.say".to_owned());
    ceiling.insert("loc.position".to_owned());
    ceiling.insert("speech.transcribe".to_owned());
    ceiling.insert("completely.bogus.cap".to_owned());
    ledger.set_allowed(ceiling);

    assert!(!ledger.allowed().contains("completely.bogus.cap"));
    assert!(ledger.allowed().contains("chat.say"));
    assert!(ledger.allowed().contains("loc.position"));

    assert!(ledger.is_granted("chat.say"));
    assert!(!ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("speech.transcribe"));

    let effective_wildcard = ledger.effective();
    assert!(effective_wildcard.contains("chat.say"));
    assert!(!effective_wildcard.contains("loc.position"));
    assert!(!effective_wildcard.contains("speech.transcribe"));

    let mut with_explicit_sensor = BTreeSet::new();
    with_explicit_sensor.insert("*".to_owned());
    with_explicit_sensor.insert("loc.position".to_owned());
    ledger.set_granted(with_explicit_sensor);
    assert!(ledger.is_granted("loc.position"));
    assert!(ledger.effective().contains("loc.position"));
    assert!(!ledger.effective().contains("speech.transcribe"));

    let mut full = CapLedger::new(BTreeSet::new(), false);
    full.set_allowed(catalog_names());
    assert!(full.effective().is_empty());
}
