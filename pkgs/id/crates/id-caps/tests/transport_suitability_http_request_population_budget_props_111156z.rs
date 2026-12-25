//! Property-based tests for `transport_suitability`, `http_request`, and `population_budget`.
//!
//! Covers `TransportSuitability` declaration validation and `transport_preflight`
//! blocking/upgrade invariants, `http.request` method/header/body/binding validation
//! and response header filtering, and `PopulationPolicy` / `StandingPopulation` /
//! `EventMeter` cap and fixed-window rate invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES,
    SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS, bindings_for, filter_response_headers,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PolicyError, PopulationPolicy,
    PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use proptest::prelude::*;

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

proptest! {
    #[test]
    fn transport_suitability_validation_and_preflight_invariants(
        latency in arb_latency_class(),
        carrier in arb_carrier(),
        hz in 1u32..=MAX_TICK_HZ,
        comfort_rtt in 1u32..=MAX_COMFORTABLE_RTT_MS,
        client_rtt in 1u32..=(MAX_COMFORTABLE_RTT_MS + 5_000),
        min_tier in 0u8..=MAX_CARRIER_TIER,
        client_tier in 0u8..=MAX_CARRIER_TIER,
        supports_asymmetric in any::<bool>(),
    ) {
        let target_tick_hz = if latency == LatencyClass::Async { None } else { Some(hz) };
        let decl = TransportSuitability {
            latency_class: latency,
            target_tick_hz,
            max_comfortable_rtt_ms: Some(comfort_rtt),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Polling degrades responsiveness.".to_owned()),
        };
        prop_assert!(decl.validate().is_ok());

        // Async with target_tick_hz, tier > MAX_CARRIER_TIER, and overlapping carriers are refused.
        if latency == LatencyClass::Async {
            let mut bad_async = decl.clone();
            bad_async.target_tick_hz = Some(hz);
            prop_assert!(bad_async.validate().is_err());
        }
        let mut bad_tier = decl.clone();
        bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(bad_tier.validate().is_err());

        let mut overlap = decl.clone();
        overlap.degraded_carriers.push(DeliveryCarrier::Quic);
        prop_assert!(overlap.validate().is_err());

        // Preflight blocking occurs iff client_tier < min_tier.
        let client = ClientTransport {
            carrier,
            poll_interval_ms: Some(1_000),
            rtt_ms: Some(client_rtt),
            carrier_tier: Some(client_tier),
        };
        let preflight = transport_preflight(&decl, &client);
        prop_assert_eq!(preflight.blocks(), client_tier < min_tier);

        let has_rtt_warn = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::RttAboveComfort);
        prop_assert_eq!(has_rtt_warn, client_rtt > comfort_rtt);

        // Every suggested upgrade carrier must be strictly more capable than `carrier` and not degraded.
        for hint in &preflight.upgrade_hints {
            prop_assert!(*hint > carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!decl.degraded_carriers.contains(hint));
        }
    }

    #[test]
    fn http_request_validation_bindings_and_response_filtering(
        host_label in "[a-z][a-z0-9]{1,12}",
        header_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        resp_idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        header_val in "[A-Za-z0-9._:/ -]{1,40}",
        secret_name in "[a-z][a-z0-9._-]{1,24}",
        body_text in "[A-Za-z0-9 ]{1,64}",
    ) {
        let header_val_trimmed = header_val.trim();
        prop_assume!(!header_val_trimmed.is_empty());

        let host = format!("{host_label}.example.com");
        let url = format!("https://{host}/v1/items");
        let req_header = SAFE_REQUEST_HEADERS[header_idx];

        // Valid POST request with safe header and bounded body succeeds.
        let args = serde_json::json!({
            "url": url,
            "method": "post",
            "headers": { req_header.to_ascii_uppercase(): header_val_trimmed },
            "body": body_text,
        });
        let parsed = validate_http_request(&args).unwrap();
        prop_assert_eq!(parsed.method, HttpMethod::Post);
        prop_assert_eq!(parsed.host, host);
        prop_assert_eq!(parsed.headers, vec![(req_header.to_owned(), header_val_trimmed.to_owned())]);
        prop_assert_eq!(parsed.body, body_text.as_bytes());

        // GET with non-empty body is refused.
        let get_with_body = serde_json::json!({
            "url": format!("https://{host_label}.example.com/v1/items"),
            "method": "GET",
            "body": body_text,
        });
        prop_assert!(validate_http_request(&get_with_body).is_err());

        // Credential headers like Authorization are always refused for programs.
        let forbidden_hdr = serde_json::json!({
            "url": format!("https://{host_label}.example.com/v1/items"),
            "headers": { "Authorization": "Bearer secret" },
        });
        prop_assert!(validate_http_request(&forbidden_hdr).is_err());

        // Overlong header value or body is refused.
        let overlong_val = "a".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + 1);
        let bad_hdr_len = serde_json::json!({
            "url": format!("https://{host_label}.example.com/v1/items"),
            "headers": { req_header: overlong_val },
        });
        prop_assert!(validate_http_request(&bad_hdr_len).is_err());

        let overlong_body = "b".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
        let bad_body_len = serde_json::json!({
            "url": format!("https://{host_label}.example.com/v1/items"),
            "method": "POST",
            "body": overlong_body,
        });
        prop_assert!(validate_http_request(&bad_body_len).is_err());

        // Operator host-header binding works for custom credential headers and refuses safe/unbindable headers.
        let binding = HostHeaderBinding {
            entry: format!("{host_label}.example.com"),
            header: "X-Api-Key".to_owned(),
            secret: secret_name.clone(),
        };
        let checked = validate_host_header_bindings(&[binding]).unwrap();
        prop_assert_eq!(checked.len(), 1);
        prop_assert_eq!(&checked[0].header, "x-api-key");
        prop_assert_eq!(bindings_for(&checked, &format!("https://{host_label}.example.com/path")).len(), 1);
        prop_assert!(bindings_for(&checked, "https://other.example.org/path").is_empty());

        let bad_safe_bind = HostHeaderBinding {
            entry: format!("{host_label}.example.com"),
            header: req_header.to_owned(),
            secret: secret_name,
        };
        prop_assert!(validate_host_header_bindings(&[bad_safe_bind]).is_err());

        // Response header filter keeps safe headers, drops Set-Cookie and overlong values.
        let resp_hdr = SAFE_RESPONSE_HEADERS[resp_idx];
        let too_long = vec![b'x'; MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1];
        let filtered = filter_response_headers([
            (resp_hdr, header_val_trimmed.as_bytes()),
            ("Set-Cookie", b"sid=secret"),
            ("etag", too_long.as_slice()),
        ]);
        prop_assert!(!filtered.contains_key("set-cookie"));
        if resp_hdr != "etag" {
            prop_assert_eq!(filtered.get(resp_hdr).map(String::as_str), Some(header_val_trimmed));
        }
    }

    #[test]
    fn population_budget_caps_and_fixed_window_metering(
        cap in 0u32..=6u32,
        events in 0u32..=6u32,
        window_secs in 1u64..=MAX_WINDOW_SECS,
        now_secs in 0u64..10_000_000u64,
    ) {
        let mut registry = RoleRegistry::new("test-world");
        let _ = registry.install_starters("owner", 1);
        let role = registry
            .records()
            .first()
            .map(|r| r.definition.name.clone())
            .unwrap_or_else(|| "visitor".to_owned());

        let mut policy = PopulationPolicy::default();
        prop_assert!(policy.is_unlimited());
        policy.population_caps.insert(role.clone(), cap);
        policy.event_budgets.insert(role.clone(), EventBudget { events, window_secs });
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.validate(&registry), Ok(()));

        // Unknown role and invalid window bounds fail validation.
        let mut bad_role = PopulationPolicy::default();
        bad_role.population_caps.insert("no_such_role_xyz".to_owned(), 1);
        prop_assert_eq!(
            bad_role.validate(&registry),
            Err(PolicyError::UnknownRole("no_such_role_xyz".to_owned()))
        );

        let mut bad_win = PopulationPolicy::default();
        bad_win.event_budgets.insert(role.clone(), EventBudget { events: 1, window_secs: 0 });
        prop_assert_eq!(bad_win.validate(&registry), Err(PolicyError::BadWindow(role.clone())));

        // StandingPopulation admits up to `cap`, allows idempotent re-admit, refuses cap+1.
        let mut pop = StandingPopulation::new();
        for i in 0..cap {
            let key = format!("k{i}");
            prop_assert_eq!(pop.admit(&policy, &role, &key), Ok(()));
            prop_assert_eq!(pop.admit(&policy, &role, &key), Ok(()));
        }
        prop_assert_eq!(pop.count(&role), cap as usize);
        prop_assert_eq!(
            pop.admit(&policy, &role, "overflow-key"),
            Err(PopulationRefusal::CapReached { role: role.clone(), cap })
        );
        if cap > 0 {
            prop_assert!(pop.release(&role, "k0"));
            prop_assert!(!pop.release(&role, "k0"));
            prop_assert_eq!(pop.admit(&policy, &role, "overflow-key"), Ok(()));
        }

        // EventMeter charges exactly `events` in a window, then reports Exhausted until next window.
        let mut meter = EventMeter::new();
        prop_assert_eq!(meter.charge(&policy, "unlimited_role", now_secs), Charge::Unlimited);
        for i in 0..events {
            prop_assert_eq!(
                meter.charge(&policy, &role, now_secs),
                Charge::Charged { remaining: events - i - 1 }
            );
        }
        let exhausted = meter.charge(&policy, &role, now_secs);
        let window_start = now_secs - (now_secs % window_secs);
        let expected_reset = window_start.saturating_add(window_secs);
        match exhausted {
            Charge::Exhausted(notice) => {
                prop_assert_eq!(notice.role, role.clone());
                prop_assert_eq!(notice.used, events);
                prop_assert_eq!(notice.limit, events);
                prop_assert_eq!(notice.resets_at_secs, expected_reset);
            }
            other => prop_assert!(false, "expected Exhausted, got {other:?}"),
        }
        prop_assert_eq!(meter.exhausted(&policy, now_secs).len(), 1);

        // Next window resets cleanly when it does not saturate.
        if let Some(next_window) = window_start.checked_add(window_secs) {
            prop_assert!(meter.exhausted(&policy, next_window).is_empty());
            if events > 0 {
                prop_assert_eq!(
                    meter.charge(&policy, &role, next_window),
                    Charge::Charged { remaining: events - 1 }
                );
            }
        }
    }
}
