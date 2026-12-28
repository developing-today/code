//! Contract tests pinning `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes`):
//!
//! 1. `parse_loc_watch_interval_ms` acceptance and refusal branches, plus exact
//!    5-key `subscription_refused_event` JSON encoding for every failure path.
//! 2. `result_event` exact key-set invariants across `Ok`, `Err` without reason,
//!    `Err` with advisory reason, and `MAX_EVENT_BYTES` oversized fallback with
//!    special JSON characters in `id`.
//! 3. `CapLedger::decide` delegation equivalence to `decide_for(cap, true)` and
//!    `LocationReading::refuse_beyond_ceiling` exact boundary wire encoding.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, MAX_EVENT_BYTES,
    MIN_LOC_WATCH_INTERVAL_MS, parse_loc_watch_interval_ms, result_event,
    subscription_refused_event,
};
use serde_json::{Map, Value, json};

fn parse_object(raw: &str, label: &str) -> Result<Map<String, Value>, String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|err| format!("{label}: invalid JSON ({err}): {raw}"))?;
    match parsed {
        Value::Object(map) => Ok(map),
        other => Err(format!("{label}: expected JSON object, got {other}")),
    }
}

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn parse_loc_watch_interval_ms_and_subscription_refused_wire_diagnostics() -> Result<(), String> {
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:5000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:60000"),
        Ok(60_000)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:18446744073709551615"),
        Ok(u64::MAX)
    );

    let bad_specs: [(&str, &str); 10] = [
        ("", "not a loc.watch spec"),
        ("time.tick:5000", "not a loc.watch spec"),
        ("loc.watchx", "not a loc.watch spec"),
        ("loc.watch_5000", "not a loc.watch spec"),
        ("loc.watch:", "loc.watch interval is not a number"),
        ("loc.watch:-1", "loc.watch interval is not a number"),
        ("loc.watch:abc", "loc.watch interval is not a number"),
        (
            "loc.watch:18446744073709551616",
            "loc.watch interval is not a number",
        ),
        ("loc.watch:0", "loc.watch interval below the floor"),
        ("loc.watch:4999", "loc.watch interval below the floor"),
    ];

    for (spec, expected_reason) in bad_specs {
        let err = match parse_loc_watch_interval_ms(spec) {
            Ok(ms) => {
                return Err(format!(
                    "expected error for spec {spec:?}, got Ok({ms})"
                ));
            }
            Err(err) => err,
        };
        assert_eq!(err, CapError::bad_args_with(expected_reason));
        assert_eq!(err.code(), "bad_args");
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let raw = subscription_refused_event(spec, &err);
        let obj = parse_object(&raw, spec)?;
        assert_eq!(obj.len(), 5);
        assert_eq!(obj.get("cap"), Some(&json!("subscription")));
        assert_eq!(obj.get("spec"), Some(&json!(spec)));
        assert_eq!(obj.get("ok"), Some(&json!(false)));
        assert_eq!(obj.get("error"), Some(&json!("bad_args")));
        assert_eq!(obj.get("reason"), Some(&json!(expected_reason)));
    }

    Ok(())
}

#[test]
fn result_event_key_sets_and_json_escaping_across_ok_err_and_oversized() -> Result<(), String> {
    let values: [(&str, Value); 6] = [
        ("ok-null", json!(null)),
        ("ok-bool", json!(true)),
        ("ok-num", json!(42)),
        ("ok-str", json!("hello")),
        ("ok-arr", json!([1, 2, 3])),
        ("ok-obj", json!({"nested": "ok"})),
    ];

    for (id, value) in values {
        let raw = result_event(id, Ok(value.clone()));
        let obj = parse_object(&raw, id)?;
        assert_eq!(obj.len(), 4);
        assert_eq!(obj.get("cap"), Some(&json!("result")));
        assert_eq!(obj.get("id"), Some(&json!(id)));
        assert_eq!(obj.get("ok"), Some(&json!(true)));
        assert_eq!(obj.get("value"), Some(&value));
        assert!(!obj.contains_key("error"));
        assert!(!obj.contains_key("reason"));
    }

    let plain_err_raw = result_event("err-plain", Err(CapError::denied()));
    let plain_err = parse_object(&plain_err_raw, "err-plain")?;
    assert_eq!(plain_err.len(), 4);
    assert_eq!(plain_err.get("cap"), Some(&json!("result")));
    assert_eq!(plain_err.get("id"), Some(&json!("err-plain")));
    assert_eq!(plain_err.get("ok"), Some(&json!(false)));
    assert_eq!(plain_err.get("error"), Some(&json!("cap_denied")));
    assert!(!plain_err.contains_key("value"));
    assert!(!plain_err.contains_key("reason"));

    let reasoned_err_raw = result_event("err-reason", Err(CapError::actor_denied_with("restarted")));
    let reasoned_err = parse_object(&reasoned_err_raw, "err-reason")?;
    assert_eq!(reasoned_err.len(), 5);
    assert_eq!(reasoned_err.get("cap"), Some(&json!("result")));
    assert_eq!(reasoned_err.get("id"), Some(&json!("err-reason")));
    assert_eq!(reasoned_err.get("ok"), Some(&json!(false)));
    assert_eq!(reasoned_err.get("error"), Some(&json!("actor_denied")));
    assert_eq!(reasoned_err.get("reason"), Some(&json!("restarted")));
    assert!(!reasoned_err.contains_key("value"));

    let special_id = "req-\"quoted\"\\slash\nline-λ";
    let huge_payload = "x".repeat(MAX_EVENT_BYTES);

    let huge_ok_raw = result_event(special_id, Ok(json!(huge_payload)));
    assert!(huge_ok_raw.len() <= MAX_EVENT_BYTES);
    let huge_ok = parse_object(&huge_ok_raw, "huge-ok")?;
    assert_eq!(huge_ok.len(), 4);
    assert_eq!(huge_ok.get("cap"), Some(&json!("result")));
    assert_eq!(huge_ok.get("id"), Some(&json!(special_id)));
    assert_eq!(huge_ok.get("ok"), Some(&json!(false)));
    assert_eq!(huge_ok.get("error"), Some(&json!("result_too_large")));
    assert!(!huge_ok.contains_key("value"));
    assert!(!huge_ok.contains_key("reason"));

    let huge_err_raw = result_event(special_id, Err(CapError::failed_with("r".repeat(MAX_EVENT_BYTES))));
    assert!(huge_err_raw.len() <= MAX_EVENT_BYTES);
    let huge_err = parse_object(&huge_err_raw, "huge-err")?;
    assert_eq!(huge_err.len(), 4);
    assert_eq!(huge_err.get("cap"), Some(&json!("result")));
    assert_eq!(huge_err.get("id"), Some(&json!(special_id)));
    assert_eq!(huge_err.get("ok"), Some(&json!(false)));
    assert_eq!(huge_err.get("error"), Some(&json!("result_too_large")));
    assert!(!huge_err.contains_key("value"));
    assert!(!huge_err.contains_key("reason"));

    Ok(())
}

#[test]
fn cap_ledger_decide_delegation_and_location_precision_ceiling_wire_contract() -> Result<(), String>
{
    let mut ledger = CapLedger::new(string_set(&["*"]), true);
    ledger.set_allowed(string_set(&["players", "loc.position"]));

    assert_eq!(ledger.decide("no.such.cap"), Decision::Deny(CapError::unknown()));
    assert_eq!(
        ledger.decide("time.tick"),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(ledger.decide("players"), Decision::Allow);
    assert_eq!(
        ledger.decide("loc.position"),
        Decision::Deny(CapError::consent_required())
    );

    let mut grant_on_use = CapLedger::new(BTreeSet::new(), true);
    grant_on_use.set_allowed(string_set(&["players", "speech.capture"]));
    assert_eq!(grant_on_use.decide("players"), Decision::AllowAndGrant);
    assert_eq!(grant_on_use.decide("players"), Decision::Allow);
    assert_eq!(
        grant_on_use.decide("speech.capture"),
        Decision::Deny(CapError::consent_required())
    );

    let mut strict = CapLedger::new(BTreeSet::new(), false);
    strict.set_allowed(string_set(&["players"]));
    assert_eq!(strict.decide("players"), Decision::Deny(CapError::denied()));

    let reading = LocationReading {
        lat: 44.5819,
        lon: -91.2243,
        accuracy_m: 25.0,
        fix_age_ms: 1_500,
        source: LocationSource::Network,
    };
    assert_eq!(reading.refuse_beyond_ceiling(25.0), Ok(()));
    assert_eq!(reading.refuse_beyond_ceiling(50.0), Ok(()));

    let ceiling_err = match reading.refuse_beyond_ceiling(24.9) {
        Ok(()) => return Err(String::from("expected precision_ceiling error")),
        Err(err) => err,
    };
    assert_eq!(ceiling_err, CapError::precision_ceiling());

    let raw = result_event("loc-req-1", Err(ceiling_err));
    let obj = parse_object(&raw, "loc-req-1")?;
    assert_eq!(obj.len(), 5);
    assert_eq!(obj.get("cap"), Some(&json!("result")));
    assert_eq!(obj.get("id"), Some(&json!("loc-req-1")));
    assert_eq!(obj.get("ok"), Some(&json!(false)));
    assert_eq!(obj.get("error"), Some(&json!("outside_ceiling")));
    assert_eq!(obj.get("reason"), Some(&json!("precision_ceiling")));

    Ok(())
}
