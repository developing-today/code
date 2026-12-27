//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3 (`## 3. Response Events
//! and Error Codes`) wire envelopes for `LocationReading::refuse_beyond_ceiling`
//! and `loc_watch_reading_event`, `LocationConsent` / `SpeechCaptureConsent` /
//! `SpeechMicrophone` refusal mappings, exact 4-key vs 5-key `result_event` and
//! `subscription_refused_event` JSON shapes across all 7 error codes and 7
//! standardized advisory reasons, and sensor-cap `CapLedger::decide_for`
//! Step 3/4/5 precedence.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationConsent, LocationReading, LocationSource,
    SpeechCaptureConsent, SpeechMicrophone, is_sensor_cap, loc_watch_reading_event,
    loc_watch_revocation_event, result_event, subscription_refused_event,
};

fn parse_obj(raw: &str) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|err| format!("invalid JSON: {err}"))?;
    value
        .as_object()
        .cloned()
        .ok_or_else(|| "expected JSON object".to_owned())
}

#[test]
fn section_3_location_reading_precision_ceiling_and_exact_wire_keys() -> Result<(), String> {
    let reading = LocationReading {
        lat: 44.5786,
        lon: -91.2265,
        accuracy_m: 10.0,
        fix_age_ms: 250,
        source: LocationSource::Gnss,
    };
    reading.validate().map_err(|err| err.to_string())?;

    // Exact ceiling match is accepted; any accuracy_m strictly above ceiling is refused.
    assert_eq!(reading.refuse_beyond_ceiling(10.0), Ok(()));
    assert_eq!(
        reading.refuse_beyond_ceiling(9.999),
        Err(CapError::precision_ceiling())
    );

    let err_obj = parse_obj(&result_event("loc1", Err(CapError::precision_ceiling())))?;
    assert_eq!(err_obj.len(), 5);
    assert_eq!(err_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(err_obj.get("id"), Some(&serde_json::json!("loc1")));
    assert_eq!(err_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(
        err_obj.get("error"),
        Some(&serde_json::json!("outside_ceiling"))
    );
    assert_eq!(
        err_obj.get("reason"),
        Some(&serde_json::json!("precision_ceiling"))
    );

    // LocationReading::to_json has exact 5 keys; loc_watch_reading_event adds "cap":"loc.watch" (6 keys).
    for (source, expected_str) in [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ] {
        let r = LocationReading { source, ..reading };
        let base = r
            .to_json()
            .as_object()
            .cloned()
            .ok_or_else(|| "to_json must be an object".to_owned())?;
        assert_eq!(base.len(), 5);
        assert_eq!(base.get("source"), Some(&serde_json::json!(expected_str)));

        let event = parse_obj(&loc_watch_reading_event(&r))?;
        assert_eq!(event.len(), 6);
        assert_eq!(event.get("cap"), Some(&serde_json::json!("loc.watch")));
        assert_eq!(event.get("source"), Some(&serde_json::json!(expected_str)));
        assert_eq!(event.get("fix_age_ms"), Some(&serde_json::json!(250)));
    }

    let revoked = parse_obj(&loc_watch_revocation_event())?;
    assert_eq!(revoked.len(), 3);
    assert_eq!(revoked.get("cap"), Some(&serde_json::json!("loc.watch")));
    assert_eq!(revoked.get("event"), Some(&serde_json::json!("revoked")));
    assert_eq!(
        revoked.get("reason"),
        Some(&serde_json::json!("consent_withdrawn"))
    );

    Ok(())
}

#[test]
fn section_3_consent_and_microphone_refusals_render_five_key_wire_events() -> Result<(), String> {
    assert_eq!(LocationConsent::Granted.refusal(), None);
    assert_eq!(SpeechCaptureConsent::Granted.refusal(), None);
    assert_eq!(SpeechMicrophone::Available.refusal(), None);

    let cases = [
        (
            LocationConsent::ConsentRequired.refusal(),
            "cap_denied",
            "consent_required",
        ),
        (
            LocationConsent::OsPermissionDenied.refusal(),
            "cap_denied",
            "os_permission_denied",
        ),
        (
            SpeechCaptureConsent::ConsentRequired.refusal(),
            "cap_denied",
            "consent_required",
        ),
        (
            SpeechMicrophone::Unavailable.refusal(),
            "unknown_cap",
            "device_lacks_affordance",
        ),
    ];

    for (maybe_err, expected_code, expected_reason) in cases {
        let err = maybe_err.ok_or_else(|| format!("expected refusal {expected_reason}"))?;
        let res = parse_obj(&result_event("req-1", Err(err.clone())))?;
        assert_eq!(res.len(), 5);
        assert_eq!(res.get("ok"), Some(&serde_json::json!(false)));
        assert_eq!(res.get("error"), Some(&serde_json::json!(expected_code)));
        assert_eq!(res.get("reason"), Some(&serde_json::json!(expected_reason)));

        let sub = parse_obj(&subscription_refused_event("loc.watch:5000", &err))?;
        assert_eq!(sub.len(), 5);
        assert_eq!(sub.get("cap"), Some(&serde_json::json!("subscription")));
        assert_eq!(sub.get("spec"), Some(&serde_json::json!("loc.watch:5000")));
        assert_eq!(sub.get("ok"), Some(&serde_json::json!(false)));
        assert_eq!(sub.get("error"), Some(&serde_json::json!(expected_code)));
        assert_eq!(sub.get("reason"), Some(&serde_json::json!(expected_reason)));
    }

    Ok(())
}

#[test]
fn section_3_all_seven_base_codes_omit_reason_and_all_seven_advisory_constructors_include_it()
-> Result<(), String> {
    let base_errors = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    for (err, expected_code) in base_errors {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason(), None);

        let res = parse_obj(&result_event("id1", Err(err.clone())))?;
        assert_eq!(res.len(), 4);
        assert_eq!(res.get("error"), Some(&serde_json::json!(expected_code)));
        assert!(!res.contains_key("reason"));

        let sub = parse_obj(&subscription_refused_event("players", &err))?;
        assert_eq!(sub.len(), 4);
        assert_eq!(sub.get("error"), Some(&serde_json::json!(expected_code)));
        assert!(!sub.contains_key("reason"));
    }

    let advisory_errors = [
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
    for (err, expected_code, expected_reason) in advisory_errors {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let res = parse_obj(&result_event("id2", Err(err)))?;
        assert_eq!(res.len(), 5);
        assert_eq!(res.get("error"), Some(&serde_json::json!(expected_code)));
        assert_eq!(res.get("reason"), Some(&serde_json::json!(expected_reason)));
    }

    Ok(())
}

#[test]
fn section_3_sensor_caps_respect_step_3_actor_denied_and_step_5_consent_required() {
    let sensor_caps = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    let allowed: BTreeSet<String> = sensor_caps.iter().map(|s| (*s).to_owned()).collect();

    // Wildcard grant + grant_on_use=true must still hit Step 5 (consent_required)
    // and never mint a durable grant for any sensor cap.
    let mut wildcard_grants = BTreeSet::new();
    wildcard_grants.insert("*".to_owned());
    let mut ledger = CapLedger::new(wildcard_grants, true);
    ledger.set_allowed(allowed.clone());

    for cap in sensor_caps {
        assert!(is_sensor_cap(cap));
        assert_eq!(
            ledger.decide_for(cap, true),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(cap));
        // Step 3 (actor_denied) precedes Step 4/5 even when ungranted.
        assert_eq!(
            ledger.decide_for(cap, false),
            Decision::Deny(CapError::actor_denied())
        );
    }

    // Explicit grant allows when actor_permits=true (Step 4), but actor_permits=false
    // still fails at Step 3 (actor_denied).
    ledger.set_granted(allowed);
    for cap in sensor_caps {
        assert_eq!(ledger.decide_for(cap, true), Decision::Allow);
        assert_eq!(
            ledger.decide_for(cap, false),
            Decision::Deny(CapError::actor_denied())
        );
    }
}
