//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3
//! (`## 3. Response Events and Error Codes`): exhaustive 7 `CapErrorCode` wire
//! codes, all 6 `*_with` and 7 standardized advisory `"reason"` constructors,
//! `LocationReading` + `loc_watch_reading_event` across all 4 `LocationSource`
//! variants plus `loc_watch_revocation_event`, and `CapLedger::decide_for`
//! 7-step precedence with `grant_on_use` durability.
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side contract test
//! executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, loc_watch_reading_event,
    loc_watch_revocation_event, result_event, subscription_refused_event,
};

#[test]
fn section_3_all_7_error_codes_and_standardized_advisory_constructors() {
    let bare_cases = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    for (err, expected_code) in bare_cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason(), None);
        let wire = result_event("r-bare", Err(err));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&wire).ok(),
            Some(serde_json::json!({
                "cap": "result",
                "id": "r-bare",
                "ok": false,
                "error": expected_code,
            }))
        );
    }

    let custom_with_cases = [
        (
            CapError::denied_with("custom_denied"),
            "cap_denied",
            "custom_denied",
        ),
        (
            CapError::unknown_with("custom_unknown"),
            "unknown_cap",
            "custom_unknown",
        ),
        (
            CapError::bad_args_with("custom_args"),
            "bad_args",
            "custom_args",
        ),
        (
            CapError::failed_with("custom_fail"),
            "failed",
            "custom_fail",
        ),
        (
            CapError::actor_denied_with("restarted"),
            "actor_denied",
            "restarted",
        ),
        (
            CapError::outside_ceiling_with("custom_ceil"),
            "outside_ceiling",
            "custom_ceil",
        ),
    ];
    let standardized_cases = [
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

    for (err, expected_code, expected_reason) in
        custom_with_cases.into_iter().chain(standardized_cases)
    {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let res_wire = result_event("r-std", Err(err.clone()));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&res_wire).ok(),
            Some(serde_json::json!({
                "cap": "result",
                "id": "r-std",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            }))
        );

        let sub_wire = subscription_refused_event("loc.watch:5000", &err);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&sub_wire).ok(),
            Some(serde_json::json!({
                "cap": "subscription",
                "spec": "loc.watch:5000",
                "ok": false,
                "error": expected_code,
                "reason": expected_reason,
            }))
        );
    }
}

#[test]
fn section_3_loc_watch_reading_all_four_sources_and_revocation_event() {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire_name) in sources {
        assert_eq!(source.as_str(), wire_name);
        assert_eq!(LocationSource::parse(wire_name), Some(source));

        let reading = LocationReading {
            lat: 44.5812,
            lon: -91.2248,
            accuracy_m: 12.5,
            fix_age_ms: 250,
            source,
        };
        assert!(reading.validate().is_ok());
        assert_eq!(
            reading.to_json(),
            serde_json::json!({
                "lat": 44.5812,
                "lon": -91.2248,
                "accuracy_m": 12.5,
                "fix_age_ms": 250,
                "source": wire_name,
            })
        );

        let watch_wire = loc_watch_reading_event(&reading);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&watch_wire).ok(),
            Some(serde_json::json!({
                "cap": "loc.watch",
                "lat": 44.5812,
                "lon": -91.2248,
                "accuracy_m": 12.5,
                "fix_age_ms": 250,
                "source": wire_name,
            }))
        );
    }

    let revoked = loc_watch_revocation_event();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&revoked).ok(),
        Some(serde_json::json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn",
        }))
    );
}

#[test]
fn section_3_decide_for_precedence_and_grant_on_use_durability() {
    // Step 2 (`outside_ceiling`) beats `actor_permits == false`, explicit grant, and `grant_on_use`.
    let mut ceiling_ledger = CapLedger::new(BTreeSet::from(["chat.say".to_owned()]), true);
    ceiling_ledger.set_allowed(BTreeSet::new());
    assert_eq!(
        ceiling_ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // Step 3 (`actor_denied`) beats explicit grant and `grant_on_use`.
    let mut actor_ledger = CapLedger::new(BTreeSet::from(["chat.say".to_owned()]), true);
    assert_eq!(
        actor_ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );

    // Step 6 (`AllowAndGrant`) durably inserts into `granted()`, so the next call hits step 4 (`Allow`).
    let mut grant_ledger = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(grant_ledger.decide("chat.say"), Decision::AllowAndGrant);
    assert!(grant_ledger.granted().contains("chat.say"));
    assert_eq!(grant_ledger.decide("chat.say"), Decision::Allow);
    if let Some(usage) = grant_ledger.usage().get("chat.say") {
        assert_eq!(usage.allowed, 2);
        assert_eq!(usage.denied, 0);
    }

    // Step 7 (`denied`) when `grant_on_use == false` and not granted.
    let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(
        strict_ledger.decide("chat.say"),
        Decision::Deny(CapError::denied())
    );
    assert!(!strict_ledger.granted().contains("chat.say"));
    if let Some(usage) = strict_ledger.usage().get("chat.say") {
        assert_eq!(usage.allowed, 0);
        assert_eq!(usage.denied, 1);
    }
}
