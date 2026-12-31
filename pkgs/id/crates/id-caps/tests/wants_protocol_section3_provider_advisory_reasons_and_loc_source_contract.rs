//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (Response Events and Error Codes):
//! provider-specific advisory `"reason"` wire payloads (`id_caps::http_request` and
//! `id_caps::ws_connect`), `loc.watch` reading/revocation envelopes across all four
//! `LocationSource` wire strings, and `CapLedger::decide_for` / `set_allowed` invariants.
//!
//! Refs #31813

use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, UNKNOWN_CAP_USAGE_KEY,
    loc_watch_reading_event, loc_watch_revocation_event, result_event, subscription_refused_event,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const HTTP_REQUEST_BAD_ARGS_REASONS: [&str; 9] = [
    "method_not_allowed",
    "malformed_args",
    "malformed_url",
    "body_not_allowed",
    "body_too_large",
    "too_many_headers",
    "header_not_allowed",
    "header_value_invalid",
    "duplicate_header",
];

const WS_CONNECT_BAD_ARGS_REASONS: [&str; 12] = [
    "malformed_args",
    "malformed_url",
    "too_many_protocols",
    "protocol_invalid",
    "duplicate_protocol",
    "message_cap_out_of_range",
    "idle_timeout_out_of_range",
    "port_invalid",
    "protocol_not_allowed",
    "host_invalid",
    "message_too_large",
    "one_of_text_or_data",
];

#[test]
fn http_request_provider_advisory_reasons_wire_shapes() -> Result<(), serde_json::Error> {
    for reason in HTTP_REQUEST_BAD_ARGS_REASONS {
        let err = CapError::bad_args_with(reason);
        assert_eq!(err.code(), "bad_args");
        assert_eq!(err.reason().map(String::as_str), Some(reason));

        let res_raw = result_event("http-1", Err(err.clone()));
        let res_json: Value = serde_json::from_str(&res_raw)?;
        assert_eq!(
            res_json,
            json!({
                "cap": "result",
                "id": "http-1",
                "ok": false,
                "error": "bad_args",
                "reason": reason,
            })
        );

        let sub_raw = subscription_refused_event("http.request", &err);
        let sub_json: Value = serde_json::from_str(&sub_raw)?;
        assert_eq!(
            sub_json,
            json!({
                "cap": "subscription",
                "spec": "http.request",
                "ok": false,
                "error": "bad_args",
                "reason": reason,
            })
        );
    }

    let failed = CapError::failed_with("response_too_large");
    assert_eq!(failed.code(), "failed");
    assert_eq!(
        failed.reason().map(String::as_str),
        Some("response_too_large")
    );

    let failed_json: Value = serde_json::from_str(&result_event("http-2", Err(failed)))?;
    assert_eq!(
        failed_json,
        json!({
            "cap": "result",
            "id": "http-2",
            "ok": false,
            "error": "failed",
            "reason": "response_too_large",
        })
    );

    Ok(())
}

#[test]
fn ws_connect_provider_advisory_reasons_wire_shapes() -> Result<(), serde_json::Error> {
    for reason in WS_CONNECT_BAD_ARGS_REASONS {
        let err = CapError::bad_args_with(reason);
        assert_eq!(err.code(), "bad_args");
        assert_eq!(err.reason().map(String::as_str), Some(reason));

        let res_raw = result_event("ws-1", Err(err.clone()));
        let res_json: Value = serde_json::from_str(&res_raw)?;
        assert_eq!(
            res_json,
            json!({
                "cap": "result",
                "id": "ws-1",
                "ok": false,
                "error": "bad_args",
                "reason": reason,
            })
        );

        let sub_raw = subscription_refused_event("ws.connect", &err);
        let sub_json: Value = serde_json::from_str(&sub_raw)?;
        assert_eq!(
            sub_json,
            json!({
                "cap": "subscription",
                "spec": "ws.connect",
                "ok": false,
                "error": "bad_args",
                "reason": reason,
            })
        );
    }

    let failed = CapError::failed_with("protocol_not_offered");
    assert_eq!(failed.code(), "failed");
    assert_eq!(
        failed.reason().map(String::as_str),
        Some("protocol_not_offered")
    );

    let failed_json: Value = serde_json::from_str(&result_event("ws-2", Err(failed)))?;
    assert_eq!(
        failed_json,
        json!({
            "cap": "result",
            "id": "ws-2",
            "ok": false,
            "error": "failed",
            "reason": "protocol_not_offered",
        })
    );

    Ok(())
}

#[test]
fn loc_watch_reading_all_sources_and_revocation_wire_contract() -> Result<(), serde_json::Error> {
    let cases = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];

    for (source, wire) in cases {
        assert_eq!(source.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(source));

        let reading = LocationReading {
            lat: 44.5819,
            lon: -91.2268,
            accuracy_m: 12.5,
            fix_age_ms: 420,
            source,
        };
        assert!(reading.validate().is_ok());

        let event_json: Value = serde_json::from_str(&loc_watch_reading_event(&reading))?;
        assert_eq!(
            event_json,
            json!({
                "cap": "loc.watch",
                "lat": 44.5819,
                "lon": -91.2268,
                "accuracy_m": 12.5,
                "fix_age_ms": 420,
                "source": wire,
            })
        );
    }

    assert_eq!(LocationSource::parse("bluetooth"), None);

    let revoked_json: Value = serde_json::from_str(&loc_watch_revocation_event())?;
    assert_eq!(
        revoked_json,
        json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn",
        })
    );

    Ok(())
}

#[test]
fn cap_ledger_set_allowed_filters_unknown_and_wildcard_and_aggregates_unknown_usage() {
    let granted: BTreeSet<String> = [String::from("*")].into_iter().collect();
    let mut ledger = CapLedger::new(granted, true);

    let ceiling: BTreeSet<String> = [
        String::from("time.now"),
        String::from("loc.watch"),
        String::from("*"),
        String::from("not.a.real.cap"),
    ]
    .into_iter()
    .collect();
    ledger.set_allowed(ceiling);

    assert!(ledger.allowed().contains("time.now"));
    assert!(ledger.allowed().contains("loc.watch"));
    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("not.a.real.cap"));

    // Step 1: Unknown capability aggregates under UNKNOWN_CAP_USAGE_KEY ("<unknown>")
    assert_eq!(
        ledger.decide_for("bogus.one", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("bogus.two", true),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    let unknown_usage = ledger.usage().get(UNKNOWN_CAP_USAGE_KEY);
    assert_eq!(unknown_usage.map(|u| (u.allowed, u.denied)), Some((0, 2)));

    // Step 4: Wildcard grants allowed non-sensor cap
    assert_eq!(ledger.decide_for("time.now", true), Decision::Allow);
    // Step 5: Wildcard and grant_on_use never mint a durable sensor grant
    assert_eq!(
        ledger.decide_for("loc.watch", true),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.watch"));
}
