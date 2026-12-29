//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes):
//! - `LocationReading::validate` exact range and finiteness boundaries
//! - `LocationReading::refuse_beyond_ceiling` precision ceiling boundary (`CapError::precision_ceiling`)
//! - `CapLedger::effective` and `CapLedger::is_granted` wildcard-vs-sensor and `set_granted` semantics
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{CapError, CapLedger, LocationReading, LocationSource};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn location_reading_validate_and_precision_ceiling_enforce_exact_boundaries() -> TestResult {
    let valid_edge = LocationReading {
        lat: -90.0,
        lon: 180.0,
        accuracy_m: 0.0,
        fix_age_ms: 0,
        source: LocationSource::Gnss,
    };
    valid_edge.validate()?;
    assert_eq!(valid_edge.refuse_beyond_ceiling(0.0), Ok(()));

    let precise = LocationReading {
        lat: 90.0,
        lon: -180.0,
        accuracy_m: 25.0,
        fix_age_ms: 100,
        source: LocationSource::Network,
    };
    precise.validate()?;
    assert_eq!(precise.refuse_beyond_ceiling(25.0), Ok(()));
    assert_eq!(
        precise.refuse_beyond_ceiling(24.99),
        Err(CapError::precision_ceiling())
    );

    let bad_cases = [
        (
            LocationReading {
                lat: 90.1,
                ..valid_edge
            },
            "lat out of range",
        ),
        (
            LocationReading {
                lat: f64::NAN,
                ..valid_edge
            },
            "lat out of range",
        ),
        (
            LocationReading {
                lon: -180.1,
                ..valid_edge
            },
            "lon out of range",
        ),
        (
            LocationReading {
                lon: f64::INFINITY,
                ..valid_edge
            },
            "lon out of range",
        ),
        (
            LocationReading {
                accuracy_m: -0.1,
                ..valid_edge
            },
            "accuracy_m out of range",
        ),
        (
            LocationReading {
                accuracy_m: f64::NAN,
                ..valid_edge
            },
            "accuracy_m out of range",
        ),
    ];
    for (reading, expected_msg) in bad_cases {
        let Err(err) = reading.validate() else {
            return Err(format!("expected {expected_msg} to fail validation").into());
        };
        assert!(err.to_string().contains(expected_msg));
    }
    Ok(())
}

#[test]
fn cap_ledger_effective_and_is_granted_enforce_wildcard_sensor_boundary() {
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), false);
    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "chat.say".to_owned(),
        "loc.watch".to_owned(),
        "speech.capture".to_owned(),
    ]));

    // Wildcard "*" reaches allowed non-sensor caps only.
    assert!(ledger.is_granted("time.now"));
    assert!(ledger.is_granted("chat.say"));
    assert!(!ledger.is_granted("loc.watch"));
    assert!(!ledger.is_granted("speech.capture"));
    assert_eq!(
        ledger.effective(),
        BTreeSet::from(["time.now".to_owned(), "chat.say".to_owned()])
    );

    // Explicitly granting one sensor cap adds it to effective() only if allowed.
    ledger.set_granted(BTreeSet::from([
        "*".to_owned(),
        "loc.watch".to_owned(),
        "loc.position".to_owned(), // outside allowed set
    ]));
    assert!(ledger.is_granted("loc.watch"));
    assert!(!ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("speech.capture"));
    assert_eq!(
        ledger.effective(),
        BTreeSet::from([
            "time.now".to_owned(),
            "chat.say".to_owned(),
            "loc.watch".to_owned(),
        ])
    );
}
