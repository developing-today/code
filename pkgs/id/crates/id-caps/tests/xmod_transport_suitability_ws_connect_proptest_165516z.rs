//! Cross-module property-based tests for [`id_caps::transport_suitability`] and
//! [`id_caps::ws_connect`].
//!
//! Verifies transport declaration validation, blocking-tier preflight
//! monotonicity, WebSocket connection argument bounds, HTTP-twin allowlist
//! admission parity, subprotocol negotiation safety, and `ws.send`/`ws.close`
//! validation.

use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use id_caps::ws_connect::{
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MIN_WS_IDLE_TIMEOUT_MS, WsPayload, check_negotiated_protocol, validate_ws_close,
    validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

fn latency_class_strategy() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn carrier_strategy() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

fn host_label_strategy() -> impl Strategy<Value = String> {
    r"[a-z][a-z0-9]{0,8}\.example\.com"
}

fn protocol_token_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,15}"
}

proptest! {
    #[test]
    fn transport_suitability_validation_and_blocking_tier_monotonicity(
        latency_class in latency_class_strategy(),
        tick_hz in prop::option::of(1u32..=MAX_TICK_HZ),
        comfortable_rtt in prop::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        min_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
        supports_asymmetric in any::<bool>(),
        client_carrier in carrier_strategy(),
        client_rtt in prop::option::of(1u32..=(MAX_COMFORTABLE_RTT_MS * 2)),
        client_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
        poll_interval_ms in prop::option::of(1u32..=5_000u32),
    ) {
        let effective_tick_hz = if latency_class == LatencyClass::Async {
            None
        } else {
            tick_hz
        };

        let declared = TransportSuitability {
            latency_class,
            target_tick_hz: effective_tick_hz,
            max_comfortable_rtt_ms: comfortable_rtt,
            min_carrier_tier: min_tier,
            supports_asymmetric,
            preferred_carriers: vec![DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: None,
        };
        prop_assert!(declared.validate().is_ok());

        let client = ClientTransport {
            carrier: client_carrier,
            poll_interval_ms,
            rtt_ms: client_rtt,
            carrier_tier: client_tier,
        };

        let result = transport_preflight(&declared, &client);
        let expected_blocking = matches!(
            (client_tier, min_tier),
            (Some(actual), Some(required)) if actual < required
        );
        prop_assert_eq!(result.blocks(), expected_blocking);
        prop_assert!(
            result
                .warnings
                .iter()
                .all(|w| w.blocking == (w.kind == TransportWarningKind::BelowMinTier))
        );
        prop_assert!(!result.upgrade_hints.contains(&client_carrier));

        let has_non_blocking = result
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);
        if !has_non_blocking {
            prop_assert!(result.upgrade_hints.is_empty());
        }
    }

    #[test]
    fn websocket_carrier_validates_bounds_and_http_twin_allowlist(
        host in host_label_strategy(),
        secure in any::<bool>(),
        protocols in prop::collection::btree_set(
            protocol_token_strategy(),
            0..=MAX_WS_CONNECT_PROTOCOLS,
        ),
        max_message_bytes in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_timeout_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
    ) {
        prop_assert!(DeliveryCarrier::WebSocket.pushes());
        prop_assert!(DeliveryCarrier::WebSocket.bidirectional());

        let ws_scheme = if secure { "wss" } else { "ws" };
        let url = format!("{ws_scheme}://{host}/live");
        // Allowlist entries are bare hosts (optional :port), not URLs;
        // ws_entry_admits checks the entry against the URL's HTTP twin.
        let entry = host.clone();
        let protocol_vec: Vec<String> = protocols.into_iter().collect();

        let validated_url = validate_ws_url(&url);
        prop_assert_eq!(validated_url.as_deref(), Some(host.as_str()));
        prop_assert!(ws_entry_admits(&entry, &url));

        let args = json!({
            "url": url,
            "protocols": protocol_vec,
            "max_message_bytes": max_message_bytes,
            "idle_timeout_ms": idle_timeout_ms,
        });
        let validated = validate_ws_connect(&args);
        prop_assert!(validated.is_ok());
        if let Ok(conn) = validated {
            prop_assert_eq!(&conn.host, &host);
            prop_assert_eq!(conn.max_message_bytes, max_message_bytes);
            prop_assert_eq!(conn.idle_timeout_ms, idle_timeout_ms);
            prop_assert_eq!(conn.protocols, protocol_vec);
        }

        // Credentials and fragments must always be rejected.
        let with_fragment = format!("{ws_scheme}://{host}/live#frag");
        prop_assert!(validate_ws_url(&with_fragment).is_none());
        prop_assert!(!ws_entry_admits(&entry, &with_fragment));
    }

    #[test]
    fn negotiated_protocol_and_send_close_enforce_contracts(
        offered in prop::collection::btree_set(protocol_token_strategy(), 0..=4),
        candidate in protocol_token_strategy(),
        socket in any::<u64>(),
        payload in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let offered_vec: Vec<String> = offered.iter().cloned().collect();
        prop_assert_eq!(check_negotiated_protocol(&offered_vec, None).ok(), Some(None));

        let res = check_negotiated_protocol(&offered_vec, Some(&candidate));
        if offered.contains(&candidate) {
            prop_assert_eq!(res.ok(), Some(Some(candidate)));
        } else {
            prop_assert!(res.is_err());
        }

        // Exactly one of `text` or `data` is required for `ws.send`.
        let text_send = validate_ws_send(&json!({ "socket": socket, "text": payload }));
        prop_assert!(text_send.is_ok());
        if let Ok(sent) = text_send {
            prop_assert_eq!(sent.socket, socket);
            prop_assert_eq!(sent.payload, WsPayload::Text(payload.clone()));
        }

        let both_send = validate_ws_send(&json!({
            "socket": socket,
            "text": payload,
            "data": "YWJj",
        }));
        prop_assert!(both_send.is_err());

        let neither_send = validate_ws_send(&json!({ "socket": socket }));
        prop_assert!(neither_send.is_err());

        let closed = validate_ws_close(&json!({ "socket": socket }));
        prop_assert_eq!(closed.ok(), Some(socket));
    }
}
