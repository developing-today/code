//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`Response Events and Error Codes`):
//! location reading validation, precision-ceiling refusal wire events, grant vs.
//! ceiling name validators, and wildcard vs. sensor-capability effective sets.

use std::collections::BTreeSet;

use anyhow::Result;
use id_caps::world_caps::{
    CapError, CapLedger, LocationReading, LocationSource, is_sensor_cap, result_event,
    validate_ceiling_names, validate_grant_names,
};
use serde_json::Value;

fn sample_reading(lat: f64, lon: f64, accuracy_m: f64, source: LocationSource) -> LocationReading {
    LocationReading {
        lat,
        lon,
        accuracy_m,
        fix_age_ms: 250,
        source,
    }
}

#[test]
fn location_reading_validate_enforces_coordinate_and_accuracy_bounds() {
    let min_bounds = sample_reading(-90.0, -180.0, 0.0, LocationSource::Gnss);
    assert!(min_bounds.validate().is_ok());

    let max_bounds = sample_reading(90.0, 180.0, 2500.0, LocationSource::Ip);
    assert!(max_bounds.validate().is_ok());

    let bad_lat_cases = [
        sample_reading(-90.1, 0.0, 5.0, LocationSource::Gnss),
        sample_reading(90.1, 0.0, 5.0, LocationSource::Gnss),
        sample_reading(f64::NAN, 0.0, 5.0, LocationSource::Network),
        sample_reading(f64::INFINITY, 0.0, 5.0, LocationSource::Network),
    ];
    for reading in bad_lat_cases {
        assert!(reading.validate().is_err());
    }

    let bad_lon_cases = [
        sample_reading(0.0, -180.1, 5.0, LocationSource::Gnss),
        sample_reading(0.0, 180.1, 5.0, LocationSource::Gnss),
        sample_reading(0.0, f64::NAN, 5.0, LocationSource::CallerSupplied),
        sample_reading(0.0, f64::NEG_INFINITY, 5.0, LocationSource::CallerSupplied),
    ];
    for reading in bad_lon_cases {
        assert!(reading.validate().is_err());
    }

    let bad_accuracy_cases = [
        sample_reading(44.58, -91.22, -0.01, LocationSource::Gnss),
        sample_reading(44.58, -91.22, f64::NAN, LocationSource::Network),
        sample_reading(44.58, -91.22, f64::INFINITY, LocationSource::Ip),
    ];
    for reading in bad_accuracy_cases {
        assert!(reading.validate().is_err());
    }
}

#[test]
fn location_source_round_trips_wire_names() {
    let cases = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(variant));
    }
    assert_eq!(LocationSource::parse("gps"), None);
    assert_eq!(LocationSource::parse(""), None);
}

#[test]
fn refuse_beyond_ceiling_emits_precision_ceiling_wire_event() -> Result<()> {
    let exact_boundary = sample_reading(44.58, -91.22, 50.0, LocationSource::Network);
    assert!(exact_boundary.refuse_beyond_ceiling(50.0).is_ok());

    let coarse_fix = sample_reading(44.58, -91.22, 50.5, LocationSource::Ip);
    let err = match coarse_fix.refuse_beyond_ceiling(50.0) {
        Ok(()) => anyhow::bail!("expected precision_ceiling refusal"),
        Err(err) => err,
    };
    assert_eq!(err, CapError::precision_ceiling());
    assert_eq!(err.code(), "outside_ceiling");
    assert_eq!(err.reason().map(String::as_str), Some("precision_ceiling"));

    let raw = result_event("loc-1", Err(err));
    let parsed: Value = serde_json::from_str(&raw)?;
    assert_eq!(parsed["cap"], "result");
    assert_eq!(parsed["id"], "loc-1");
    assert_eq!(parsed["ok"], false);
    assert_eq!(parsed["error"], "outside_ceiling");
    assert_eq!(parsed["reason"], "precision_ceiling");

    let ok_raw = result_event("loc-2", Ok(exact_boundary.to_json()));
    let ok_parsed: Value = serde_json::from_str(&ok_raw)?;
    assert_eq!(ok_parsed["cap"], "result");
    assert_eq!(ok_parsed["id"], "loc-2");
    assert_eq!(ok_parsed["ok"], true);
    assert_eq!(ok_parsed["value"]["source"], "network");
    assert_eq!(ok_parsed["value"]["fix_age_ms"], 250);
    Ok(())
}

#[test]
fn grant_and_ceiling_validators_enforce_wildcard_and_catalog_rules() {
    let wildcard_and_known = vec![String::from("*"), String::from("time.now")];
    assert!(validate_grant_names(&wildcard_and_known).is_ok());
    assert!(validate_ceiling_names(&wildcard_and_known).is_err());

    let known_only = vec![
        String::from("time.now"),
        String::from("loc.position"),
        String::from("speech.capture"),
    ];
    assert!(validate_grant_names(&known_only).is_ok());
    assert!(validate_ceiling_names(&known_only).is_ok());

    let unknown = vec![String::from("time.now"), String::from("nonexistent.cap")];
    assert!(validate_grant_names(&unknown).is_err());
    assert!(validate_ceiling_names(&unknown).is_err());
}

#[test]
fn cap_ledger_effective_excludes_sensor_caps_from_wildcard_until_explicitly_granted() {
    assert!(is_sensor_cap("loc.position"));
    assert!(is_sensor_cap("speech.capture"));
    assert!(!is_sensor_cap("time.now"));

    let allowed: BTreeSet<String> = [
        String::from("time.now"),
        String::from("loc.position"),
        String::from("speech.capture"),
    ]
    .into_iter()
    .collect();

    let mut wildcard_only = CapLedger::new([String::from("*")].into_iter().collect(), false);
    wildcard_only.set_allowed(allowed.clone());
    let eff = wildcard_only.effective();
    assert!(eff.contains("time.now"));
    assert!(!eff.contains("loc.position"));
    assert!(!eff.contains("speech.capture"));

    let mut wildcard_plus_loc = CapLedger::new(
        [String::from("*"), String::from("loc.position")]
            .into_iter()
            .collect(),
        false,
    );
    wildcard_plus_loc.set_allowed(allowed);
    let eff_with_loc = wildcard_plus_loc.effective();
    assert!(eff_with_loc.contains("time.now"));
    assert!(eff_with_loc.contains("loc.position"));
    assert!(!eff_with_loc.contains("speech.capture"));
}
