//! Contract tests locking `WANTS_PROTOCOL.md` Section 3
//! (`## 3. Response Events and Error Codes`) against `id_caps::world_caps`:
//! - All 7 stable `CapErrorCode` wire values and advisory `"reason"` omissions/inclusions
//! - All 7 standardized `CapError` advisory reason constructors plus stale `"restarted"`
//! - `loc_watch_reading_event` and `loc_watch_revocation_event` exact JSON wire shapes
//! - `CapLedger::effective()`, `is_granted()`, `set_allowed()` unknown filtering, and
//!   `decide_for()` wildcard vs sensor-cap precedence.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, catalog_names, is_sensor_cap,
    loc_watch_reading_event, loc_watch_revocation_event, result_event, subscription_refused_event,
};
use serde_json::{Value, json};

fn parse_event_json(raw: &str) -> Value {
    match serde_json::from_str(raw) {
        Ok(val) => val,
        Err(err) => {
            assert!(err.to_string().is_empty(), "invalid event JSON: {err}");
            Value::Null
        }
    }
}

#[test]
fn section3_all_seven_cap_error_codes_and_reasonless_wire_envelopes() {
    let cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];

    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason(), None);

        let req_ev = parse_event_json(&result_event("req-1", Err(err.clone())));
        assert_eq!(
            req_ev,
            json!({"cap": "result", "id": "req-1", "ok": false, "error": expected_code})
        );
        assert!(req_ev.get("reason").is_none());

        let sub_ev = parse_event_json(&subscription_refused_event("time.tick:1000", &err));
        assert_eq!(
            sub_ev,
            json!({"cap": "subscription", "spec": "time.tick:1000", "ok": false, "error": expected_code})
        );
        assert!(sub_ev.get("reason").is_none());
    }

    // Success envelope carries {"cap":"result","id","ok":true,"value"} and no error/reason.
    let ok_ev = parse_event_json(&result_event("req-ok", Ok(json!({"now": 42}))));
    assert_eq!(
        ok_ev,
        json!({"cap": "result", "id": "req-ok", "ok": true, "value": {"now": 42}})
    );
}

#[test]
fn section3_standardized_advisory_reason_constructors_and_restarted_refusal() {
    let cases = [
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
        (
            CapError::actor_denied_with("restarted"),
            "actor_denied",
            "restarted",
        ),
    ];

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let req_ev = parse_event_json(&result_event("r-adv", Err(err.clone())));
        assert_eq!(
            req_ev,
            json!({
                "cap": "result",
                "id": "r-adv",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );

        let sub_ev = parse_event_json(&subscription_refused_event("loc.watch:5000", &err));
        assert_eq!(
            sub_ev,
            json!({
                "cap": "subscription",
                "spec": "loc.watch:5000",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );
    }
}

#[test]
fn section3_loc_watch_reading_and_revocation_event_wire_shapes() {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];

    for (source, expected_str) in sources {
        let reading = LocationReading {
            lat: 44.5819,
            lon: -91.2246,
            accuracy_m: 12.5,
            fix_age_ms: 150,
            source,
        };
        let ev = parse_event_json(&loc_watch_reading_event(&reading));
        assert_eq!(
            ev,
            json!({
                "cap": "loc.watch",
                "lat": 44.5819,
                "lon": -91.2246,
                "accuracy_m": 12.5,
                "fix_age_ms": 150,
                "source": expected_str,
            })
        );
    }

    let revoked = parse_event_json(&loc_watch_revocation_event());
    assert_eq!(
        revoked,
        json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn",
        })
    );
}

#[test]
fn section3_wildcard_effective_excludes_sensors_and_actor_denied_never_grants() {
    let sensors = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];

    // Wildcard `*` with full catalog allowed still excludes all 5 sensor caps.
    let mut granted = BTreeSet::new();
    granted.insert("*".to_owned());
    let mut ledger = CapLedger::new(granted, true);
    let mut allowed_with_bogus = catalog_names();
    allowed_with_bogus.insert("not.a.real.capability".to_owned());
    ledger.set_allowed(allowed_with_bogus);

    // Unknown names passed to set_allowed are silently dropped.
    assert!(!ledger.allowed().contains("not.a.real.capability"));

    let effective = ledger.effective();
    assert!(effective.contains("time.now"));
    assert!(effective.contains("http.fetch"));
    for sensor in sensors {
        assert!(is_sensor_cap(sensor));
        assert!(!effective.contains(sensor));
        assert!(!ledger.is_granted(sensor));
        assert_eq!(
            ledger.decide_for(sensor, true),
            Decision::Deny(CapError::consent_required())
        );
        // Neither `*` nor `grant_on_use` ever mints a durable sensor grant.
        assert!(!ledger.granted().contains(sensor));
    }

    // Explicitly granting one sensor cap makes only that sensor cap effective.
    let mut explicit = BTreeSet::new();
    explicit.insert("*".to_owned());
    explicit.insert("loc.position".to_owned());
    ledger.set_granted(explicit);
    assert!(ledger.is_granted("loc.position"));
    assert!(ledger.effective().contains("loc.position"));
    assert_eq!(ledger.decide_for("loc.position", true), Decision::Allow);
    assert!(!ledger.is_granted("loc.watch"));

    // Actor denial (step 3) precedes grant_on_use (step 6) and never mints a grant.
    let mut actor_ledger = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(
        actor_ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!actor_ledger.granted().contains("chat.say"));
    if let Some(usage) = actor_ledger.usage().get("chat.say") {
        assert_eq!(usage.allowed, 0);
        assert_eq!(usage.denied, 1);
    } else {
        assert!(actor_ledger.usage().contains_key("chat.say"));
    }
}
