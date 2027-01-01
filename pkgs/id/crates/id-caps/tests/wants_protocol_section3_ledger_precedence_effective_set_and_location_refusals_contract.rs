//! Contract tests locking `WANTS_PROTOCOL.md` Section 3 (Response Events and
//! Error Codes, lines 153-230) ledger effective-set, validation, usage
//! accounting, and location refusal invariants against `id_caps::world_caps`.

use std::collections::BTreeSet;

use anyhow::Result;
use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, UNKNOWN_CAP_USAGE_KEY,
    loc_watch_reading_event, loc_watch_revocation_event, result_event, subscription_refused_event,
    validate_ceiling_names, validate_grant_names,
};
use serde_json::{Value, json};

#[test]
fn ledger_effective_set_is_granted_and_wildcard_sensor_exclusion() {
    let mut ledger = CapLedger::new(BTreeSet::from([String::from("*")]), false);
    assert!(!ledger.grant_on_use());
    ledger.set_allowed(BTreeSet::from([
        String::from("time.now"),
        String::from("chat.say"),
        String::from("loc.position"),
        String::from("speech.transcribe"),
        String::from("layout.inspect.background"),
    ]));

    // Wildcard reaches allowed non-sensor caps only.
    assert!(ledger.is_granted("time.now"));
    assert!(ledger.is_granted("chat.say"));
    assert!(!ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("speech.transcribe"));
    assert!(!ledger.is_granted("layout.inspect.background"));
    assert!(!ledger.is_granted("kv.get"));

    assert_eq!(
        ledger.effective(),
        BTreeSet::from([String::from("chat.say"), String::from("time.now")])
    );

    // Explicitly granting one sensor cap adds it to effective() only if allowed.
    ledger.set_granted(BTreeSet::from([
        String::from("*"),
        String::from("loc.position"),
        String::from("loc.watch"),
    ]));
    assert!(ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("loc.watch"));
    assert_eq!(
        ledger.effective(),
        BTreeSet::from([
            String::from("chat.say"),
            String::from("loc.position"),
            String::from("time.now"),
        ])
    );
}

#[test]
fn validate_grant_and_ceiling_names_enforce_catalog_and_wildcard_rules() {
    let valid_grants = [String::from("time.now"), String::from("*")];
    assert!(validate_grant_names(&valid_grants).is_ok());

    let invalid_grants = [String::from("time.now"), String::from("not.a.cap")];
    assert!(validate_grant_names(&invalid_grants).is_err());

    let valid_ceiling = [String::from("time.now"), String::from("loc.position")];
    assert!(validate_ceiling_names(&valid_ceiling).is_ok());

    let wildcard_ceiling = [String::from("time.now"), String::from("*")];
    assert!(validate_ceiling_names(&wildcard_ceiling).is_err());

    let unknown_ceiling = [String::from("no.such.cap")];
    assert!(validate_ceiling_names(&unknown_ceiling).is_err());
}

#[test]
fn location_reading_validation_precision_ceiling_and_wire_events() -> Result<()> {
    // LocationSource wire round-trip and unknown rejection.
    for (source, wire) in [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ] {
        assert_eq!(source.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(source));
    }
    assert_eq!(LocationSource::parse("gps"), None);

    // Valid reading at exact precision ceiling passes; beyond ceiling fails with precision_ceiling.
    let reading = LocationReading {
        lat: 44.5819,
        lon: -91.2254,
        accuracy_m: 25.0,
        fix_age_ms: 100,
        source: LocationSource::Network,
    };
    reading.validate()?;
    assert_eq!(reading.refuse_beyond_ceiling(25.0), Ok(()));
    let refused = reading.refuse_beyond_ceiling(24.99);
    assert_eq!(refused, Err(CapError::precision_ceiling()));
    if let Err(err) = refused {
        let ev: Value = serde_json::from_str(&result_event("loc-1", Err(err)))?;
        assert_eq!(
            ev,
            json!({
                "cap": "result",
                "id": "loc-1",
                "ok": false,
                "error": "outside_ceiling",
                "reason": "precision_ceiling"
            })
        );
    }

    // Out-of-range coordinates or negative/non-finite accuracy fail validate().
    let bad_lat = LocationReading {
        lat: 90.1,
        ..reading
    };
    assert!(bad_lat.validate().is_err());
    let bad_lon = LocationReading {
        lon: -180.1,
        ..reading
    };
    assert!(bad_lon.validate().is_err());
    let bad_acc = LocationReading {
        accuracy_m: -0.5,
        ..reading
    };
    assert!(bad_acc.validate().is_err());
    let nan_lat = LocationReading {
        lat: f64::NAN,
        ..reading
    };
    assert!(nan_lat.validate().is_err());

    // loc_watch_reading_event matches to_json() + "cap":"loc.watch" and revocation matches verbatim.
    let reading_ev: Value = serde_json::from_str(&loc_watch_reading_event(&reading))?;
    assert_eq!(reading_ev["cap"], json!("loc.watch"));
    assert_eq!(reading_ev["source"], json!("network"));

    let revoke_ev: Value = serde_json::from_str(&loc_watch_revocation_event())?;
    assert_eq!(
        revoke_ev,
        json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        })
    );

    Ok(())
}

#[test]
fn decide_for_usage_aggregation_and_wire_refusal_envelopes() -> Result<()> {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    assert!(ledger.grant_on_use());
    ledger.set_allowed(BTreeSet::from([
        String::from("time.now"),
        String::from("loc.watch"),
    ]));

    // Literal "<unknown>" and arbitrary unknown names aggregate in UNKNOWN_CAP_USAGE_KEY.
    assert_eq!(
        ledger.decide(UNKNOWN_CAP_USAGE_KEY),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide("bogus.cap"),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger
            .usage()
            .get(UNKNOWN_CAP_USAGE_KEY)
            .map(|u| (u.allowed, u.denied)),
        Some((0, 2))
    );

    // Actor denial never triggers grant_on_use and increments denied usage.
    let actor_res = ledger.decide_for("time.now", false);
    assert_eq!(actor_res, Decision::Deny(CapError::actor_denied()));
    assert!(!ledger.granted().contains("time.now"));
    assert_eq!(
        ledger
            .usage()
            .get("time.now")
            .map(|u| (u.allowed, u.denied)),
        Some((0, 1))
    );

    // Subscription refusal wire rendering for consent_required on ungranted sensor cap.
    let sensor_res = ledger.decide("loc.watch");
    assert_eq!(sensor_res, Decision::Deny(CapError::consent_required()));
    if let Decision::Deny(err) = sensor_res {
        let sub_ev: Value =
            serde_json::from_str(&subscription_refused_event("loc.watch:5000", &err))?;
        assert_eq!(
            sub_ev,
            json!({
                "cap": "subscription",
                "spec": "loc.watch:5000",
                "ok": false,
                "error": "cap_denied",
                "reason": "consent_required"
            })
        );
    }

    Ok(())
}
