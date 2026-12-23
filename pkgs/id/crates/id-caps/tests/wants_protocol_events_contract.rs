//! Contract tests binding `WANTS_PROTOCOL.md` Section 3 (Response Events and
//! Error Codes), `CapLedger::decide_for` precedence, `loc.watch` event wire
//! shapes, and `CLIENT_CATALOG_ENTRIES` invariants to `id_caps::world_caps`.
//!
//! Oracle: `id_caps::world_caps` (`result_event`, `subscription_refused_event`,
//! `CapError`, `CapLedger`, `LocationReading`, `LocationSource`,
//! `loc_watch_reading_event`, `loc_watch_revocation_event`,
//! `parse_loc_watch_interval_ms`, `Subscription::parse`, and
//! `CLIENT_CATALOG_ENTRIES`) is authoritative; wire outputs and protocol doc
//! invariants must remain aligned.

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, CapError, CapLedger, Decision,
    DefaultCeiling, LocationReading, LocationSource, MAX_EVENT_BYTES, MIN_LOC_WATCH_INTERVAL_MS,
    ProviderSide, Subscription, UNKNOWN_CAP_USAGE_KEY, is_sensor_cap, loc_watch_reading_event,
    loc_watch_revocation_event, parse_loc_watch_interval_ms, result_event,
    subscription_refused_event,
};
use proptest::prelude::*;

const WANTS_PROTOCOL_MD: &str = include_str!("../WANTS_PROTOCOL.md");

#[test]
fn result_event_enforces_max_event_bytes_and_replaces_with_result_too_large()
-> Result<(), Box<dyn Error>> {
    // Oracle: any serialized result_event exceeding MAX_EVENT_BYTES (whether Ok
    // payload or Err with a huge advisory reason) is replaced with the exact
    // result_too_large refusal shape and fits within MAX_EVENT_BYTES.
    let huge_payload = "x".repeat(MAX_EVENT_BYTES);
    let ok_oversized = result_event("req-ok", Ok(serde_json::json!({ "blob": huge_payload })));
    assert!(ok_oversized.len() <= MAX_EVENT_BYTES);
    let parsed_ok: serde_json::Value = serde_json::from_str(&ok_oversized)?;
    assert_eq!(parsed_ok["cap"], "result");
    assert_eq!(parsed_ok["id"], "req-ok");
    assert_eq!(parsed_ok["ok"], false);
    assert_eq!(parsed_ok["error"], "result_too_large");
    assert!(parsed_ok.get("value").is_none());
    assert!(parsed_ok.get("reason").is_none());

    let huge_reason = "r".repeat(MAX_EVENT_BYTES);
    let err_oversized = result_event("req-err", Err(CapError::failed_with(huge_reason)));
    assert!(err_oversized.len() <= MAX_EVENT_BYTES);
    let parsed_err: serde_json::Value = serde_json::from_str(&err_oversized)?;
    assert_eq!(parsed_err["cap"], "result");
    assert_eq!(parsed_err["id"], "req-err");
    assert_eq!(parsed_err["ok"], false);
    assert_eq!(parsed_err["error"], "result_too_large");
    assert!(parsed_err.get("reason").is_none());
    Ok(())
}

#[test]
fn standardized_cap_error_reasons_match_wire_codes() -> Result<(), Box<dyn Error>> {
    // Oracle: every standardized advisory reason constructor on CapError emits
    // its documented wire error code and exact advisory reason string in both
    // result_event and subscription_refused_event.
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

    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));

        let req_ev: serde_json::Value = serde_json::from_str(&result_event("r0", Err(err.clone())))?;
        assert_eq!(req_ev["cap"], "result");
        assert_eq!(req_ev["id"], "r0");
        assert_eq!(req_ev["ok"], false);
        assert_eq!(req_ev["error"], expected_code);
        assert_eq!(req_ev["reason"], expected_reason);

        let sub_ev: serde_json::Value =
            serde_json::from_str(&subscription_refused_event("loc.watch:5000", &err))?;
        assert_eq!(sub_ev["cap"], "subscription");
        assert_eq!(sub_ev["spec"], "loc.watch:5000");
        assert_eq!(sub_ev["ok"], false);
        assert_eq!(sub_ev["error"], expected_code);
        assert_eq!(sub_ev["reason"], expected_reason);
    }
    Ok(())
}

#[test]
fn cap_ledger_decide_for_enforces_precedence_and_sensor_exclusion() -> Result<(), Box<dyn Error>> {
    // Oracle: CapLedger::decide_for checks in strict order:
    // 1) unknown_cap (aggregated under UNKNOWN_CAP_USAGE_KEY),
    // 2) outside_ceiling,
    // 3) actor_denied (never mints a grant),
    // 4) explicit grant or wildcard (non-sensor only),
    // 5) ungranted sensor cap -> cap_denied + reason "consent_required",
    // 6) grant_on_use -> AllowAndGrant,
    // 7) cap_denied.
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), true);
    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "loc.position".to_owned(),
        "speech.capture".to_owned(),
    ]));

    // 1. Unknown capability aggregates under UNKNOWN_CAP_USAGE_KEY.
    assert_eq!(
        ledger.decide_for("totally.bogus.cap", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger
            .usage()
            .get(UNKNOWN_CAP_USAGE_KEY)
            .map(|u| u.denied),
        Some(1)
    );

    // 2. Outside ceiling beats actor_permits=false and wildcard grant.
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // 3. Actor denied beats wildcard grant and never mutates grants.
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );

    // 4. Wildcard grants allowed non-sensor cap.
    assert_eq!(ledger.decide_for("time.now", true), Decision::Allow);

    // 5. Wildcard + grant_on_use never grant sensor caps.
    for sensor in ["loc.position", "speech.capture"] {
        assert!(is_sensor_cap(sensor));
        assert_eq!(
            ledger.decide_for(sensor, true),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(sensor));
    }

    // 6. grant_on_use mints a durable grant for a non-sensor cap when not wildcarded.
    let mut gou_ledger = CapLedger::new(BTreeSet::new(), true);
    gou_ledger.set_allowed(BTreeSet::from(["time.now".to_owned()]));
    assert_eq!(
        gou_ledger.decide_for("time.now", true),
        Decision::AllowAndGrant
    );
    assert!(gou_ledger.granted().contains("time.now"));
    assert_eq!(gou_ledger.decide_for("time.now", true), Decision::Allow);

    // 7. Without grant_on_use, ungranted allowed non-sensor cap returns bare cap_denied.
    let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
    strict_ledger.set_allowed(BTreeSet::from(["time.now".to_owned()]));
    assert_eq!(
        strict_ledger.decide_for("time.now", true),
        Decision::Deny(CapError::denied())
    );
    Ok(())
}

#[test]
fn loc_watch_reading_and_revocation_events_match_wire_shape() -> Result<(), Box<dyn Error>> {
    // Oracle: loc_watch_revocation_event and loc_watch_reading_event emit the
    // exact documented JSON envelopes across all LocationSource variants.
    let revoked: serde_json::Value = serde_json::from_str(&loc_watch_revocation_event())?;
    assert_eq!(revoked["cap"], "loc.watch");
    assert_eq!(revoked["event"], "revoked");
    assert_eq!(revoked["reason"], "consent_withdrawn");

    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire_name) in sources {
        assert_eq!(LocationSource::parse(wire_name), Some(source));
        let reading = LocationReading {
            lat: 44.5819,
            lon: -91.2249,
            accuracy_m: 12.5,
            fix_age_ms: 250,
            source,
        };
        reading.validate()?;
        let ev: serde_json::Value = serde_json::from_str(&loc_watch_reading_event(&reading))?;
        assert_eq!(ev["cap"], "loc.watch");
        assert_eq!(ev["source"], wire_name);
        assert_eq!(ev["fix_age_ms"], 250);
    }
    Ok(())
}

#[test]
fn client_catalog_entries_respect_namespace_ceiling_and_doc() {
    // Oracle: every CLIENT_CATALOG_ENTRIES manifest uses the `client.` namespace,
    // ProviderSide::Client, DefaultCeiling::Excluded, passes side_contract_violation,
    // and is documented in WANTS_PROTOCOL.md.
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(
            entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            "{} must start with {CLIENT_PROVIDER_NAMESPACE}",
            entry.name
        );
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(entry.side_contract_violation(), None);
        let needle = format!("`{}`", entry.name);
        assert!(
            WANTS_PROTOCOL_MD.contains(&needle),
            "WANTS_PROTOCOL.md missing client catalog entry {}",
            entry.name
        );
    }
}

proptest! {
    #[test]
    fn oversized_result_events_always_degrade_to_result_too_large(
        id in "[a-zA-Z0-9_-]{1,32}",
        extra in 1usize..512,
    ) {
        let payload = "a".repeat(MAX_EVENT_BYTES + extra);
        let raw = result_event(&id, Ok(serde_json::json!({ "data": payload })));
        prop_assert!(raw.len() <= MAX_EVENT_BYTES);
        let parsed: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(parsed["cap"].as_str(), Some("result"));
        prop_assert_eq!(parsed["id"].as_str(), Some(id.as_str()));
        prop_assert_eq!(parsed["ok"].as_bool(), Some(false));
        prop_assert_eq!(parsed["error"].as_str(), Some("result_too_large"));
        prop_assert!(parsed.get("reason").is_none());
    }

    #[test]
    fn loc_watch_interval_floor_enforced_in_parser_and_subscription(
        below in 0u64..MIN_LOC_WATCH_INTERVAL_MS,
        delta in 0u64..60_000,
    ) {
        let sub_spec = format!("loc.watch:{below}");
        let err = parse_loc_watch_interval_ms(&sub_spec);
        prop_assert!(err.is_err());
        if let Err(cap_err) = err {
            prop_assert_eq!(cap_err.code(), "bad_args");
        }
        prop_assert_eq!(Subscription::parse(&sub_spec), Subscription::Unknown(sub_spec));

        let valid_ms = MIN_LOC_WATCH_INTERVAL_MS + delta;
        let valid_spec = format!("loc.watch:{valid_ms}");
        prop_assert_eq!(parse_loc_watch_interval_ms(&valid_spec), Ok(valid_ms));
        prop_assert_eq!(Subscription::parse(&valid_spec), Subscription::LocWatch(valid_ms));
    }
}
