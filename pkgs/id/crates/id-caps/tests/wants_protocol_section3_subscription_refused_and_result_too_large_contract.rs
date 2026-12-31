//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3 (lines 171-232):
//! `result_event` success/failure/oversized `result_too_large` fallback
//! (omitting `"reason"`), `subscription_refused_event` without a
//! `MAX_EVENT_BYTES` fallback, all 7 `CapErrorCode` wire values, all 6
//! `*_with` advisory constructors, all 7 standardized `CapError` advisory
//! constructors, and `loc_watch_reading_event` / `loc_watch_revocation_event`.

use id_caps::world_caps::{
    CapError, LocationReading, LocationSource, MAX_EVENT_BYTES, loc_watch_reading_event,
    loc_watch_revocation_event, result_event, subscription_refused_event,
};

#[test]
fn result_event_success_failure_and_oversized_fallback_omits_reason() {
    let ok_text = result_event("r1", Ok(serde_json::json!({"n": 42})));
    let parsed_ok: Result<serde_json::Value, _> = serde_json::from_str(&ok_text);
    assert_eq!(
        parsed_ok.ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "r1",
            "ok": true,
            "value": {"n": 42}
        }))
    );

    let err_plain = result_event("r2", Err(CapError::denied()));
    let parsed_plain: Result<serde_json::Value, _> = serde_json::from_str(&err_plain);
    assert_eq!(
        parsed_plain.ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "r2",
            "ok": false,
            "error": "cap_denied"
        }))
    );

    let err_reason = result_event("r3", Err(CapError::failed_with("upstream_timeout")));
    let parsed_reason: Result<serde_json::Value, _> = serde_json::from_str(&err_reason);
    assert_eq!(
        parsed_reason.ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "r3",
            "ok": false,
            "error": "failed",
            "reason": "upstream_timeout"
        }))
    );

    // Oversized Ok(value) > MAX_EVENT_BYTES -> result_too_large with no "reason".
    let huge = "a".repeat(MAX_EVENT_BYTES);
    let oversized_ok = result_event("r4", Ok(serde_json::Value::String(huge.clone())));
    let parsed_oversized_ok: Result<serde_json::Value, _> = serde_json::from_str(&oversized_ok);
    assert_eq!(
        parsed_oversized_ok.ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "r4",
            "ok": false,
            "error": "result_too_large"
        }))
    );

    // Oversized Err(error) with huge reason -> result_too_large omitting "reason".
    let oversized_err = result_event("r5", Err(CapError::failed_with(huge)));
    let parsed_oversized_err: Result<serde_json::Value, _> = serde_json::from_str(&oversized_err);
    assert_eq!(
        parsed_oversized_err.ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "r5",
            "ok": false,
            "error": "result_too_large"
        }))
    );
}

#[test]
fn subscription_refused_event_omits_max_event_bytes_fallback() {
    let plain = subscription_refused_event("time.tick:500", &CapError::bad_args());
    let parsed_plain: Result<serde_json::Value, _> = serde_json::from_str(&plain);
    assert_eq!(
        parsed_plain.ok(),
        Some(serde_json::json!({
            "cap": "subscription",
            "spec": "time.tick:500",
            "ok": false,
            "error": "bad_args"
        }))
    );

    let with_reason = subscription_refused_event("loc.watch:5000", &CapError::consent_required());
    let parsed_reason: Result<serde_json::Value, _> = serde_json::from_str(&with_reason);
    assert_eq!(
        parsed_reason.ok(),
        Some(serde_json::json!({
            "cap": "subscription",
            "spec": "loc.watch:5000",
            "ok": false,
            "error": "cap_denied",
            "reason": "consent_required"
        }))
    );

    // Unlike result_event, subscription_refused_event does NOT apply a MAX_EVENT_BYTES fallback.
    let huge_reason = "x".repeat(MAX_EVENT_BYTES + 128);
    let oversized =
        subscription_refused_event("time.tick:100", &CapError::failed_with(huge_reason.clone()));
    assert!(oversized.len() > MAX_EVENT_BYTES);
    let parsed_oversized: Result<serde_json::Value, _> = serde_json::from_str(&oversized);
    assert_eq!(
        parsed_oversized.ok(),
        Some(serde_json::json!({
            "cap": "subscription",
            "spec": "time.tick:100",
            "ok": false,
            "error": "failed",
            "reason": huge_reason
        }))
    );
}

#[test]
fn all_seven_wire_codes_six_with_constructors_and_seven_standardized_reasons() {
    let wire_codes = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    assert_eq!(wire_codes.len(), 7);
    for (err, code) in wire_codes {
        assert_eq!(err.code(), code);
        assert_eq!(err.reason(), None);
    }

    let custom_reasons = [
        (CapError::denied_with("r_den"), "cap_denied", "r_den"),
        (CapError::unknown_with("r_unk"), "unknown_cap", "r_unk"),
        (CapError::bad_args_with("r_bad"), "bad_args", "r_bad"),
        (CapError::failed_with("r_fail"), "failed", "r_fail"),
        (
            CapError::actor_denied_with("r_act"),
            "actor_denied",
            "r_act",
        ),
        (
            CapError::outside_ceiling_with("r_ceil"),
            "outside_ceiling",
            "r_ceil",
        ),
    ];
    assert_eq!(custom_reasons.len(), 6);
    for (err, code, reason) in custom_reasons {
        assert_eq!(err.code(), code);
        assert_eq!(err.reason().map(String::as_str), Some(reason));
    }

    let standardized = [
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
    assert_eq!(standardized.len(), 7);
    for (err, code, reason) in standardized {
        assert_eq!(err.code(), code);
        assert_eq!(err.reason().map(String::as_str), Some(reason));
    }
}

#[test]
fn loc_watch_reading_and_revocation_event_wire_shapes() {
    let reading = LocationReading {
        lat: 44.5812,
        lon: -91.2261,
        accuracy_m: 12.5,
        fix_age_ms: 250,
        source: LocationSource::Gnss,
    };
    let delivery = loc_watch_reading_event(&reading);
    let parsed_delivery: Result<serde_json::Value, _> = serde_json::from_str(&delivery);
    assert_eq!(
        parsed_delivery.ok(),
        Some(serde_json::json!({
            "cap": "loc.watch",
            "lat": 44.5812,
            "lon": -91.2261,
            "accuracy_m": 12.5,
            "fix_age_ms": 250,
            "source": "gnss"
        }))
    );

    let revoked = loc_watch_revocation_event();
    let parsed_revoked: Result<serde_json::Value, _> = serde_json::from_str(&revoked);
    assert_eq!(
        parsed_revoked.ok(),
        Some(serde_json::json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        }))
    );
}
