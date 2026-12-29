//! Contract tests for `WANTS_PROTOCOL.md` Section 3
//! (`## 3. Response Events and Error Codes`).
//!
//! Pins all 7 standardized `CapError` advisory `"reason"` constructors, all 6
//! custom `*_with` constructors (and `"reason"` omission on plain constructors)
//! across `result_event` and `subscription_refused_event`, plus `CapLedger`
//! usage aggregation of distinct unknown capability names under the single
//! `UNKNOWN_CAP_USAGE_KEY` (`"<unknown>"`) bucket.

use std::collections::BTreeSet;

use anyhow::Result;
use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, UNKNOWN_CAP_USAGE_KEY, result_event,
    subscription_refused_event,
};

#[test]
fn all_seven_standardized_advisory_reason_constructors_match_section3_wire_format() -> Result<()> {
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
    ];

    for (idx, (err, expected_code, expected_reason)) in cases.into_iter().enumerate() {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let id = format!("r-{idx}");
        let res_json: serde_json::Value =
            serde_json::from_str(&result_event(&id, Err(err.clone())))?;
        assert_eq!(
            res_json,
            serde_json::json!({
                "cap": "result",
                "id": id,
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );

        let sub_json: serde_json::Value =
            serde_json::from_str(&subscription_refused_event("loc.watch:5000", &err))?;
        assert_eq!(
            sub_json,
            serde_json::json!({
                "cap": "subscription",
                "spec": "loc.watch:5000",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            })
        );
    }

    Ok(())
}

#[test]
fn all_six_custom_with_constructors_emit_reason_and_plain_constructors_omit_reason() -> Result<()> {
    let with_cases = [
        (CapError::denied_with("d"), "cap_denied", "d"),
        (CapError::unknown_with("u"), "unknown_cap", "u"),
        (CapError::bad_args_with("b"), "bad_args", "b"),
        (CapError::failed_with("f"), "failed", "f"),
        (CapError::actor_denied_with("a"), "actor_denied", "a"),
        (
            CapError::outside_ceiling_with("o"),
            "outside_ceiling",
            "o",
        ),
    ];

    for (err, expected_code, expected_reason) in with_cases {
        let val: serde_json::Value = serde_json::from_str(&result_event("req-w", Err(err)))?;
        assert_eq!(val["error"], expected_code);
        assert_eq!(val["reason"], expected_reason);
    }

    let plain_cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];

    for (err, expected_code) in plain_cases {
        assert!(err.reason().is_none());
        let val: serde_json::Value = serde_json::from_str(&result_event("req-p", Err(err)))?;
        assert_eq!(val["error"], expected_code);
        assert!(val.get("reason").is_none());
    }

    Ok(())
}

#[test]
fn unknown_capability_names_aggregate_into_single_shared_usage_bucket() {
    let mut granted = BTreeSet::new();
    granted.insert("world.info".to_owned());
    let mut ledger = CapLedger::new(granted, false);
    let mut allowed = BTreeSet::new();
    allowed.insert("world.info".to_owned());
    ledger.set_allowed(allowed);

    for idx in 0..20usize {
        let unknown_name = format!("guest.invented.cap.{idx:02}");
        assert_eq!(
            ledger.decide(&unknown_name),
            Decision::Deny(CapError::unknown())
        );
    }

    assert_eq!(ledger.decide("world.info"), Decision::Allow);
    assert_eq!(
        ledger.decide_for("world.info", false),
        Decision::Deny(CapError::actor_denied())
    );

    assert_eq!(ledger.usage().len(), 2);
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 20,
        })
    );
    assert_eq!(
        ledger.usage().get("world.info"),
        Some(&CapUsage {
            allowed: 1,
            denied: 1,
        })
    );
}
