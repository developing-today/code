//! Contract tests locking `WANTS_PROTOCOL.md` Section 3 (Response Events and
//! Error Codes, lines 153–230) against `id_caps::world_caps`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, MAX_EVENT_BYTES,
    UNKNOWN_CAP_USAGE_KEY, is_sensor_cap, loc_watch_reading_event, loc_watch_revocation_event,
    result_event, subscription_refused_event,
};

#[test]
fn section3_all_seven_stable_cap_error_codes_and_constructors() {
    let base_cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];

    for (err, expected_wire) in base_cases {
        assert_eq!(err.code(), expected_wire);
        assert_eq!(err.reason(), None);
    }

    let advisory_cases = [
        (
            CapError::device_lacks_affordance(),
            "unknown_cap",
            "device_lacks_affordance",
        ),
        (CapError::asr_unavailable(), "failed", "asr_unavailable"),
        (
            CapError::consent_required(),
            "cap_denied",
            "consent_required",
        ),
        (
            CapError::isolation_boundary_violation(),
            "cap_denied",
            "isolation_boundary_violation",
        ),
        (
            CapError::os_permission_denied(),
            "cap_denied",
            "os_permission_denied",
        ),
        (
            CapError::precision_ceiling(),
            "outside_ceiling",
            "precision_ceiling",
        ),
        (CapError::no_fix(), "failed", "no_fix"),
    ];

    for (err, expected_wire, expected_reason) in advisory_cases {
        assert_eq!(err.code(), expected_wire);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
    }

    // All six *_with constructors preserve wire code and custom advisory reason.
    assert_eq!(
        CapError::denied_with("d").reason().map(String::as_str),
        Some("d")
    );
    assert_eq!(
        CapError::unknown_with("u").reason().map(String::as_str),
        Some("u")
    );
    assert_eq!(
        CapError::bad_args_with("b").reason().map(String::as_str),
        Some("b")
    );
    assert_eq!(
        CapError::failed_with("f").reason().map(String::as_str),
        Some("f")
    );
    assert_eq!(
        CapError::actor_denied_with("a")
            .reason()
            .map(String::as_str),
        Some("a")
    );
    assert_eq!(
        CapError::outside_ceiling_with("o")
            .reason()
            .map(String::as_str),
        Some("o")
    );
}

#[test]
fn section3_result_event_oversized_fallback_vs_subscription_refused_event()
-> Result<(), Box<dyn std::error::Error>> {
    // Success shape
    let ok_raw = result_event("req-1", Ok(serde_json::json!({"n": 7})));
    let ok_val: serde_json::Value = serde_json::from_str(&ok_raw)?;
    assert_eq!(ok_val["cap"], "result");
    assert_eq!(ok_val["id"], "req-1");
    assert_eq!(ok_val["ok"], true);
    assert_eq!(ok_val["value"]["n"], 7);

    // Failure with advisory reason
    let err_raw = result_event("req-2", Err(CapError::consent_required()));
    let err_val: serde_json::Value = serde_json::from_str(&err_raw)?;
    assert_eq!(err_val["cap"], "result");
    assert_eq!(err_val["id"], "req-2");
    assert_eq!(err_val["ok"], false);
    assert_eq!(err_val["error"], "cap_denied");
    assert_eq!(err_val["reason"], "consent_required");

    // Oversized Ok(value) collapses to result_too_large without reason
    let huge = "x".repeat(MAX_EVENT_BYTES + 16);
    let big_ok_raw = result_event("req-big-ok", Ok(serde_json::json!(huge)));
    let big_ok_val: serde_json::Value = serde_json::from_str(&big_ok_raw)?;
    assert_eq!(big_ok_val["ok"], false);
    assert_eq!(big_ok_val["error"], "result_too_large");
    assert!(big_ok_val.get("reason").is_none());

    // Oversized Err(error) with huge reason also collapses to result_too_large without reason
    let big_err_raw = result_event("req-big-err", Err(CapError::failed_with(huge.clone())));
    let big_err_val: serde_json::Value = serde_json::from_str(&big_err_raw)?;
    assert_eq!(big_err_val["ok"], false);
    assert_eq!(big_err_val["error"], "result_too_large");
    assert!(big_err_val.get("reason").is_none());

    // subscription_refused_event does NOT apply MAX_EVENT_BYTES fallback
    let sub_raw = subscription_refused_event("loc.watch", &CapError::failed_with(huge));
    assert!(sub_raw.len() > MAX_EVENT_BYTES);
    let sub_val: serde_json::Value = serde_json::from_str(&sub_raw)?;
    assert_eq!(sub_val["cap"], "subscription");
    assert_eq!(sub_val["spec"], "loc.watch");
    assert_eq!(sub_val["ok"], false);
    assert_eq!(sub_val["error"], "failed");
    Ok(())
}

#[test]
fn section3_loc_watch_events_and_cap_ledger_precedence() -> Result<(), Box<dyn std::error::Error>> {
    let reading = LocationReading {
        lat: 44.5802,
        lon: -91.2265,
        accuracy_m: 12.5,
        fix_age_ms: 250,
        source: LocationSource::Gnss,
    };
    let read_val: serde_json::Value = serde_json::from_str(&loc_watch_reading_event(&reading))?;
    assert_eq!(read_val["cap"], "loc.watch");
    assert_eq!(read_val["source"], "gnss");
    assert_eq!(read_val["fix_age_ms"], 250);

    let rev_val: serde_json::Value = serde_json::from_str(&loc_watch_revocation_event())?;
    assert_eq!(rev_val["cap"], "loc.watch");
    assert_eq!(rev_val["event"], "revoked");
    assert_eq!(rev_val["reason"], "consent_withdrawn");

    // Sensor cap classification
    assert!(is_sensor_cap("loc.watch"));
    assert!(is_sensor_cap("speech.transcribe"));
    assert!(is_sensor_cap("speech.capture"));
    assert!(is_sensor_cap("layout.inspect.background"));
    assert!(!is_sensor_cap("kv.get"));

    // CapLedger precedence: unknown -> outside_ceiling -> actor_denied -> granted/* -> sensor consent_required -> grant_on_use -> denied
    let mut granted = BTreeSet::new();
    granted.insert(String::from("*"));
    let mut ledger = CapLedger::new(granted, true);

    // 1. Unknown cap aggregates under UNKNOWN_CAP_USAGE_KEY
    assert_eq!(
        ledger.decide_for("not.a.real.cap", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(ledger.usage()[UNKNOWN_CAP_USAGE_KEY].denied, 1);

    // 2. Outside ceiling beats actor_denied
    let mut ceiling = BTreeSet::new();
    ceiling.insert(String::from("kv.get"));
    ceiling.insert(String::from("loc.watch"));
    ceiling.insert(String::from("*")); // set_allowed drops "*" and unknown names
    ledger.set_allowed(ceiling);
    assert_eq!(
        ledger.decide_for("kv.set", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // 3. Actor denied beats granted wildcard
    assert_eq!(
        ledger.decide_for("kv.get", false),
        Decision::Deny(CapError::actor_denied())
    );

    // 4. Wildcard allows non-sensor cap
    assert_eq!(ledger.decide("kv.get"), Decision::Allow);

    // 5. Wildcard + grant_on_use still deny ungranted sensor cap with consent_required
    assert_eq!(
        ledger.decide("loc.watch"),
        Decision::Deny(CapError::consent_required())
    );
    Ok(())
}
