//! Cross-module property-based tests for `transport_suitability` and `http_request`.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only generic name `Gemini`)
//! - Timestamp: 2026-12-26T04:50:55Z (UTC) / 2026-12-25T22:50:55-06:00 (America/Chicago)
//! - Seed: `Gemini|2026-12-26T04:50:55Z|2026-12-25T22:50:55-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES,
    MAX_SECRET_NAME_BYTES, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS, filter_response_headers,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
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

fn arb_valid_suitability() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        prop::option::of(1u32..=MAX_TICK_HZ),
        prop::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        prop::option::of(0u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        // Production contract (`TransportSuitability::validate`): a
        // `degraded_warning` must be 1..=MAX_WARNING_CHARS chars, contain
        // no control characters, and be non-empty after trimming --
        // a whitespace-only warning is rejected (see
        // `transport_suitability_props_004802z`: `" ".repeat(n)` fails,
        // and `wants_protocol_transport_suitability_contract`: `"   "`
        // fails). The previous pattern `[a-zA-Z0-9 .,:;-]{1,64}` could
        // generate an all-spaces warning, which `validate` correctly
        // rejects. That is the only rule the rest of this generator can
        // break: tick/rtt/tier are generated inside their valid ranges,
        // `Async` ticks are forced to `None`, and the fixed carrier
        // lists are distinct and disjoint -- so the reported minimal
        // input (Realtime / all-`None` bounds / preferred
        // [Quic, WebSocket] / degraded [Poll, ..]) must carry an
        // all-spaces `degraded_warning` in its truncated tail.
        // Requiring an alphanumeric first character
        // (the canonical pattern in `transport_suitability_proptest`)
        // encodes the trim-non-empty rule exactly while keeping the
        // rest of the alphabet and the 1..=64 length bound.
        prop::option::of("[a-zA-Z0-9][a-zA-Z0-9 .,:;-]{0,63}"),
    )
        .prop_map(
            |(latency_class, tick, rtt, min_tier, supports_asymmetric, degraded_warning)| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    tick
                };
                TransportSuitability {
                    latency_class,
                    target_tick_hz,
                    max_comfortable_rtt_ms: rtt,
                    min_carrier_tier: min_tier,
                    supports_asymmetric,
                    preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
                    degraded_carriers: vec![DeliveryCarrier::Poll],
                    degraded_warning,
                }
            },
        )
}

proptest! {
    #[test]
    fn transport_suitability_valid_declarations_validate_and_roundtrip_json(
        suit in arb_valid_suitability(),
    ) {
        prop_assert!(suit.validate().is_ok());
        let encoded = serde_json::to_string(&suit).unwrap();
        let decoded: TransportSuitability = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, suit);
    }

    #[test]
    fn transport_suitability_rejects_out_of_range_bounds_and_async_tick(
        bad_tick in prop_oneof![Just(0u32), (MAX_TICK_HZ + 1)..=u32::MAX],
        bad_rtt in prop_oneof![Just(0u32), (MAX_COMFORTABLE_RTT_MS + 1)..=u32::MAX],
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
        valid_tick in 1u32..=MAX_TICK_HZ,
    ) {
        let mut s = TransportSuitability {
            latency_class: LatencyClass::Interactive,
            target_tick_hz: Some(bad_tick),
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: false,
            preferred_carriers: vec![],
            degraded_carriers: vec![],
            degraded_warning: None,
        };
        prop_assert!(s.validate().is_err());

        s.target_tick_hz = None;
        s.max_comfortable_rtt_ms = Some(bad_rtt);
        prop_assert!(s.validate().is_err());

        s.max_comfortable_rtt_ms = None;
        s.min_carrier_tier = Some(bad_tier);
        prop_assert!(s.validate().is_err());

        s.min_carrier_tier = None;
        s.latency_class = LatencyClass::Async;
        s.target_tick_hz = Some(valid_tick);
        prop_assert!(s.validate().is_err());
    }

    #[test]
    fn transport_suitability_rejects_duplicate_overlapping_and_invalid_warnings(
        carrier in arb_carrier(),
        extra_chars in 1usize..=32,
    ) {
        let dup = TransportSuitability {
            latency_class: LatencyClass::TurnBased,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: vec![carrier, carrier],
            degraded_carriers: vec![],
            degraded_warning: None,
        };
        prop_assert!(dup.validate().is_err());

        let overlap = TransportSuitability {
            latency_class: LatencyClass::TurnBased,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: vec![carrier],
            degraded_carriers: vec![carrier],
            degraded_warning: None,
        };
        prop_assert!(overlap.validate().is_err());

        let overlong = TransportSuitability {
            latency_class: LatencyClass::Async,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: vec![],
            degraded_carriers: vec![],
            degraded_warning: Some("a".repeat(MAX_WARNING_CHARS + extra_chars)),
        };
        prop_assert!(overlong.validate().is_err());

        let ctrl = TransportSuitability {
            degraded_warning: Some("line1\nline2".to_owned()),
            ..overlong
        };
        prop_assert!(ctrl.validate().is_err());
    }

    #[test]
    fn transport_preflight_blocking_and_upgrade_hint_invariants(
        suit in arb_valid_suitability(),
        carrier in arb_carrier(),
        poll_interval_ms in prop::option::of(1u32..=10_000),
        rtt_ms in prop::option::of(0u32..=120_000),
        carrier_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
    ) {
        let client = ClientTransport {
            carrier,
            poll_interval_ms,
            rtt_ms,
            carrier_tier,
        };
        let preflight = transport_preflight(&suit, &client);

        let expected_below_min = matches!(
            (carrier_tier, suit.min_carrier_tier),
            (Some(t), Some(m)) if t < m
        );
        prop_assert_eq!(preflight.blocks(), expected_below_min);
        for warning in &preflight.warnings {
            prop_assert_eq!(
                warning.blocking,
                warning.kind == TransportWarningKind::BelowMinTier
            );
        }
        for hint in &preflight.upgrade_hints {
            prop_assert!(*hint > carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!suit.degraded_carriers.contains(hint));
            prop_assert!(hint.bidirectional() || suit.supports_asymmetric);
        }
    }

    #[test]
    fn http_method_parse_is_case_insensitive_and_consistent(
        idx in 0usize..5,
        lower in any::<bool>(),
    ) {
        let methods = [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
        ];
        let method = methods[idx];
        let raw = if lower {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        prop_assert_eq!(HttpMethod::parse(&raw).unwrap(), method);
        prop_assert_eq!(method.allows_body(), method != HttpMethod::Get);
        prop_assert_eq!(
            method.idempotent(),
            !matches!(method, HttpMethod::Post | HttpMethod::Patch)
        );
    }

    #[test]
    fn validate_http_request_enforces_method_body_and_header_invariants(
        safe_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        val in "[a-zA-Z0-9._/-]{1,48}",
        body_text in "[a-zA-Z0-9 ]{1,64}",
    ) {
        let header_name = SAFE_REQUEST_HEADERS[safe_idx];
        let mut headers = BTreeMap::new();
        headers.insert(header_name.to_ascii_uppercase(), val.clone());

        let valid_post = serde_json::json!({
            "url": "https://example.com/api/v1/items",
            "method": "post",
            "headers": headers,
            "body": body_text,
        });
        let req = validate_http_request(&valid_post).unwrap();
        prop_assert_eq!(req.method, HttpMethod::Post);
        prop_assert_eq!(req.host, "example.com");
        prop_assert_eq!(req.headers, vec![(header_name.to_owned(), val.clone())]);

        let get_with_body = serde_json::json!({
            "url": "https://example.com/api/v1/items",
            "method": "GET",
            "body": body_text,
        });
        prop_assert!(validate_http_request(&get_with_body).is_err());

        let dup_headers = serde_json::json!({
            "url": "https://example.com/api/v1/items",
            "headers": {
                header_name: val.clone(),
                header_name.to_ascii_uppercase(): val,
            },
        });
        prop_assert!(validate_http_request(&dup_headers).is_err());
    }

    #[test]
    fn validate_http_request_rejects_oversized_body_and_header_values(
        extra in 1usize..=64,
    ) {
        let huge_body = serde_json::json!({
            "url": "https://example.com/upload",
            "method": "PUT",
            "body": "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + extra),
        });
        prop_assert!(validate_http_request(&huge_body).is_err());

        let huge_hdr = serde_json::json!({
            "url": "https://example.com/upload",
            "headers": {
                "accept": "a".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + extra),
            },
        });
        prop_assert!(validate_http_request(&huge_hdr).is_err());
    }

    #[test]
    fn host_header_bindings_reject_safe_unbindable_and_path_escape_secrets(
        safe_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        secret in "[a-z0-9][a-z0-9._-]{0,30}",
    ) {
        // Current contract (http_request.rs `validate_host_header_bindings`,
        // via `validate_http_fetch_entry`): `entry` is a host with an
        // optional port, not a URL — a "https://…" entry is refused.
        let safe_binding = HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: SAFE_REQUEST_HEADERS[safe_idx].to_owned(),
            secret: secret.clone(),
        };
        prop_assert!(validate_host_header_bindings(&[safe_binding]).is_err());

        let valid = HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "X-Api-Key".to_owned(),
            secret: secret.clone(),
        };
        let checked = validate_host_header_bindings(&[valid]).unwrap();
        prop_assert_eq!(checked.len(), 1);
        prop_assert_eq!(checked[0].header.as_str(), "x-api-key");

        for bad_secret in ["", ".", "..", "UPPER", "has/slash"] {
            let bad = HostHeaderBinding {
                entry: "api.example.com".to_owned(),
                header: "x-api-key".to_owned(),
                secret: bad_secret.to_owned(),
            };
            prop_assert!(validate_host_header_bindings(&[bad]).is_err());
        }

        let overlong_secret = HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "x-api-key".to_owned(),
            secret: "a".repeat(MAX_SECRET_NAME_BYTES + 1),
        };
        prop_assert!(validate_host_header_bindings(&[overlong_secret]).is_err());
    }

    #[test]
    fn filter_response_headers_enforces_allowlist_and_value_cap(
        safe_idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        val in "[a-zA-Z0-9._/-]{1,40}",
    ) {
        let safe_name = SAFE_RESPONSE_HEADERS[safe_idx];
        let upper = safe_name.to_ascii_uppercase();
        let raw_val = format!("  {val}  ");
        let input: Vec<(&str, &[u8])> = vec![
            (upper.as_str(), raw_val.as_bytes()),
            ("set-cookie", b"session=secret"),
            ("authorization", b"Bearer tok"),
        ];
        let kept = filter_response_headers(input);
        prop_assert_eq!(kept.len(), 1);
        prop_assert_eq!(kept.get(safe_name).map(String::as_str), Some(val.as_str()));

        let too_big = "v".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
        let dropped = filter_response_headers(vec![(safe_name, too_big.as_bytes())]);
        prop_assert!(!dropped.contains_key(safe_name));
    }
}
