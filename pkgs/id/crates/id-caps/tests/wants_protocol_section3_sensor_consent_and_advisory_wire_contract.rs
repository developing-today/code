//! Contract tests pinning `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes`):
//! - `LocationConsent`, `SpeechCaptureConsent`, and `SpeechMicrophone` refusal mappings and
//!   5-key wire event serialization through `result_event` and `subscription_refused_event`.
//! - All 7 standardized `CapError` advisory constructors plus stale pre-restart wire shape.
//! - All 7 bare `CapError` constructors omitting `"reason"` in 4-key wire events.
//! - `CapLedger::decide` vs `decide_for` sensor-cap isolation under `*` and `grant_on_use`.
//!
//! ABI.md drift audit (20261228-042723, base `127c0a6ab131`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationConsent, SpeechCaptureConsent, SpeechMicrophone,
    is_sensor_cap, result_event, subscription_refused_event,
};

fn assert_five_key_refusal_events(
    err: &CapError,
    expected_code: &str,
    expected_reason: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(err.code(), expected_code);
    assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

    let res_wire = result_event("req-1", Err(err.clone()));
    let res_val: serde_json::Value = serde_json::from_str(&res_wire)?;
    let res_obj = res_val
        .as_object()
        .ok_or("expected JSON object from result_event")?;
    assert_eq!(res_obj.len(), 5);
    assert_eq!(res_obj.get("cap"), Some(&serde_json::json!("result")));
    assert_eq!(res_obj.get("id"), Some(&serde_json::json!("req-1")));
    assert_eq!(res_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(
        res_obj.get("error"),
        Some(&serde_json::json!(expected_code))
    );
    assert_eq!(
        res_obj.get("reason"),
        Some(&serde_json::json!(expected_reason))
    );

    let sub_wire = subscription_refused_event("loc.watch:5000", err);
    let sub_val: serde_json::Value = serde_json::from_str(&sub_wire)?;
    let sub_obj = sub_val
        .as_object()
        .ok_or("expected JSON object from subscription_refused_event")?;
    assert_eq!(sub_obj.len(), 5);
    assert_eq!(sub_obj.get("cap"), Some(&serde_json::json!("subscription")));
    assert_eq!(
        sub_obj.get("spec"),
        Some(&serde_json::json!("loc.watch:5000"))
    );
    assert_eq!(sub_obj.get("ok"), Some(&serde_json::json!(false)));
    assert_eq!(
        sub_obj.get("error"),
        Some(&serde_json::json!(expected_code))
    );
    assert_eq!(
        sub_obj.get("reason"),
        Some(&serde_json::json!(expected_reason))
    );

    Ok(())
}

#[test]
fn sensor_consent_and_microphone_refusal_mappings_and_wire_events()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(LocationConsent::Granted.refusal(), None);
    let loc_consent_err = LocationConsent::ConsentRequired
        .refusal()
        .ok_or("expected ConsentRequired refusal")?;
    assert_five_key_refusal_events(&loc_consent_err, "cap_denied", "consent_required")?;

    let loc_os_err = LocationConsent::OsPermissionDenied
        .refusal()
        .ok_or("expected OsPermissionDenied refusal")?;
    assert_five_key_refusal_events(&loc_os_err, "cap_denied", "os_permission_denied")?;

    assert_eq!(SpeechCaptureConsent::Granted.refusal(), None);
    let speech_consent_err = SpeechCaptureConsent::ConsentRequired
        .refusal()
        .ok_or("expected SpeechCaptureConsent refusal")?;
    assert_five_key_refusal_events(&speech_consent_err, "cap_denied", "consent_required")?;

    assert_eq!(SpeechMicrophone::Available.refusal(), None);
    let mic_err = SpeechMicrophone::Unavailable
        .refusal()
        .ok_or("expected SpeechMicrophone refusal")?;
    assert_five_key_refusal_events(&mic_err, "unknown_cap", "device_lacks_affordance")?;

    Ok(())
}

#[test]
fn all_seven_standardized_advisory_constructors_wire_parity()
-> Result<(), Box<dyn std::error::Error>> {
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

    for (err, code, reason) in cases {
        assert_five_key_refusal_events(&err, code, reason)?;
    }
    Ok(())
}

#[test]
fn bare_cap_error_constructors_omit_reason_and_match_all_seven_wire_codes()
-> Result<(), Box<dyn std::error::Error>> {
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
        assert!(err.reason().is_none());

        let res_wire = result_event("bare-1", Err(err.clone()));
        let res_val: serde_json::Value = serde_json::from_str(&res_wire)?;
        let res_obj = res_val
            .as_object()
            .ok_or("expected JSON object from bare result_event")?;
        assert_eq!(res_obj.len(), 4);
        assert_eq!(res_obj.get("cap"), Some(&serde_json::json!("result")));
        assert_eq!(res_obj.get("id"), Some(&serde_json::json!("bare-1")));
        assert_eq!(res_obj.get("ok"), Some(&serde_json::json!(false)));
        assert_eq!(
            res_obj.get("error"),
            Some(&serde_json::json!(expected_code))
        );
        assert!(!res_obj.contains_key("reason"));

        let sub_wire = subscription_refused_event("time.tick:1000", &err);
        let sub_val: serde_json::Value = serde_json::from_str(&sub_wire)?;
        let sub_obj = sub_val
            .as_object()
            .ok_or("expected JSON object from bare subscription_refused_event")?;
        assert_eq!(sub_obj.len(), 4);
        assert_eq!(sub_obj.get("cap"), Some(&serde_json::json!("subscription")));
        assert_eq!(
            sub_obj.get("spec"),
            Some(&serde_json::json!("time.tick:1000"))
        );
        assert_eq!(sub_obj.get("ok"), Some(&serde_json::json!(false)));
        assert_eq!(
            sub_obj.get("error"),
            Some(&serde_json::json!(expected_code))
        );
        assert!(!sub_obj.contains_key("reason"));
    }

    Ok(())
}

#[test]
fn decide_for_sensor_vs_nonsensor_all_seven_tiers_and_default_decide_wrapper() {
    let sensors = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    for cap in sensors {
        assert!(is_sensor_cap(cap));
    }

    let mut allowed: BTreeSet<String> = sensors.into_iter().map(String::from).collect();
    allowed.insert(String::from("kv.get"));

    let mut ledger = CapLedger::new(BTreeSet::from([String::from("*")]), true);
    ledger.set_allowed(allowed);

    // Wildcard grants non-sensor caps via decide() == decide_for(..., true).
    assert_eq!(ledger.decide("kv.get"), Decision::Allow);

    // Neither `*` nor `grant_on_use` reaches ungranted sensor caps.
    for cap in sensors {
        assert_eq!(
            ledger.decide(cap),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(cap));
    }

    // Explicitly granting one sensor cap allows only that sensor cap.
    ledger.set_granted(BTreeSet::from([
        String::from("*"),
        String::from("loc.position"),
    ]));
    assert_eq!(ledger.decide("loc.position"), Decision::Allow);
    assert_eq!(
        ledger.decide("loc.watch"),
        Decision::Deny(CapError::consent_required())
    );
    assert_eq!(
        ledger.decide_for("loc.position", false),
        Decision::Deny(CapError::actor_denied())
    );
}
