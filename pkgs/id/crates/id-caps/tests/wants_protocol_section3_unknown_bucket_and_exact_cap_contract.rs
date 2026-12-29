//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3
//! (`## 3. Response Events and Error Codes`): exact `MAX_EVENT_BYTES` boundary
//! for `result_event` (`Ok` and `Err` with `"reason"`), `subscription_refused_event`
//! no-truncation behavior, `UNKNOWN_CAP_USAGE_KEY` aggregation + `set_allowed`
//! wildcard filtering, and all four sensor-cap families under wildcard +
//! `grant_on_use` precedence.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY, is_sensor_cap,
    result_event, subscription_refused_event,
};

#[test]
fn section_3_result_event_exact_max_event_bytes_and_subscription_no_fallback() {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    let ok_empty = result_event("req-1", Ok(serde_json::json!("")));
    let ok_pad = "a".repeat(MAX_EVENT_BYTES - ok_empty.len());
    let ok_exact = result_event("req-1", Ok(serde_json::json!(ok_pad)));
    assert_eq!(ok_exact.len(), MAX_EVENT_BYTES);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&ok_exact).ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "req-1",
            "ok": true,
            "value": ok_pad,
        }))
    );

    let ok_over_pad = "a".repeat(MAX_EVENT_BYTES - ok_empty.len() + 1);
    let ok_over = result_event("req-1", Ok(serde_json::json!(ok_over_pad)));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&ok_over).ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "req-1",
            "ok": false,
            "error": "result_too_large",
        }))
    );

    let err_empty = result_event("req-2", Err(CapError::failed_with("")));
    let err_pad = "r".repeat(MAX_EVENT_BYTES - err_empty.len());
    let err_exact = result_event("req-2", Err(CapError::failed_with(err_pad.clone())));
    assert_eq!(err_exact.len(), MAX_EVENT_BYTES);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&err_exact).ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "req-2",
            "ok": false,
            "error": "failed",
            "reason": err_pad,
        }))
    );

    let err_over_pad = "r".repeat(MAX_EVENT_BYTES - err_empty.len() + 1);
    let err_over = result_event("req-2", Err(CapError::failed_with(err_over_pad.clone())));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&err_over).ok(),
        Some(serde_json::json!({
            "cap": "result",
            "id": "req-2",
            "ok": false,
            "error": "result_too_large",
        }))
    );

    // Unlike `result_event`, `subscription_refused_event` does not apply a
    // `MAX_EVENT_BYTES` fallback.
    let sub_refused = subscription_refused_event(
        "time.tick:1000",
        &CapError::failed_with(err_over_pad.clone()),
    );
    assert!(sub_refused.len() > MAX_EVENT_BYTES);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&sub_refused).ok(),
        Some(serde_json::json!({
            "cap": "subscription",
            "spec": "time.tick:1000",
            "ok": false,
            "error": "failed",
            "reason": err_over_pad,
        }))
    );
}

#[test]
fn section_3_unknown_cap_bucket_aggregation_and_set_allowed_filtering() {
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");

    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), true);
    ledger.set_allowed(BTreeSet::from([
        "*".to_owned(),
        "time.now".to_owned(),
        "future.unregistered.cap".to_owned(),
    ]));
    assert_eq!(
        ledger.allowed(),
        &BTreeSet::from(["time.now".to_owned()])
    );

    // The ledger was constructed with granted = {"*"}: "*" is the wildcard
    // grant shorthand, not a granted cap name, so the invariant is that
    // deciding an unknown name never changes the granted set at all.
    let granted_before = ledger.granted().clone();
    for unknown_name in ["*", "future.unregistered.cap", "custom.unknown.one"] {
        assert_eq!(
            ledger.decide_for(unknown_name, false),
            Decision::Deny(CapError::unknown())
        );
        assert_eq!(
            ledger.decide_for(unknown_name, true),
            Decision::Deny(CapError::unknown())
        );
        assert_eq!(ledger.granted(), &granted_before);
        if unknown_name != "*" {
            assert!(!ledger.granted().contains(unknown_name));
        }
        assert!(!ledger.usage().contains_key(unknown_name));
    }

    let bucket = ledger.usage().get(UNKNOWN_CAP_USAGE_KEY);
    assert!(bucket.is_some());
    if let Some(usage) = bucket {
        assert_eq!(usage.allowed, 0);
        assert_eq!(usage.denied, 6);
    }
}

#[test]
fn section_3_sensor_cap_families_precedence_and_explicit_grant_unlock() {
    let sensor_caps = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    for cap in sensor_caps {
        assert!(is_sensor_cap(cap));
    }

    let allowed: BTreeSet<String> = sensor_caps.iter().map(|s| (*s).to_owned()).collect();
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), true);
    ledger.set_allowed(allowed);

    for cap in sensor_caps {
        assert!(!ledger.is_granted(cap));
        assert!(!ledger.effective().contains(cap));
        // Step 3 (`actor_denied`) takes precedence over step 5 (`consent_required`).
        assert_eq!(
            ledger.decide_for(cap, false),
            Decision::Deny(CapError::actor_denied())
        );
        // Step 5 (`consent_required`) blocks both `*` and `grant_on_use`.
        assert_eq!(
            ledger.decide_for(cap, true),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(cap));
    }

    // Explicit durable grant unlocks each sensor cap while keeping `*` intact.
    let mut explicit: BTreeSet<String> = sensor_caps.iter().map(|s| (*s).to_owned()).collect();
    explicit.insert("*".to_owned());
    ledger.set_granted(explicit);
    for cap in sensor_caps {
        assert!(ledger.is_granted(cap));
        assert!(ledger.effective().contains(cap));
        assert_eq!(ledger.decide_for(cap, true), Decision::Allow);
    }
}
