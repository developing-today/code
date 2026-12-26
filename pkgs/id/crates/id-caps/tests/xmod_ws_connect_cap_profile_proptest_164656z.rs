//! Cross-module property tests for `ws_connect` x `cap_profile`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-25T16:46:56Z,
//! chicago=2026-12-25T10:46:56-06:00,
//! seed=Gemini|2026-12-25T16:46:56Z|2026-12-25T10:46:56-06:00.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MIN_WS_IDLE_TIMEOUT_MS, NET_CLOSE_CAP, NET_SEND_CAP, NetProtocol, WS_CLOSE_CAP,
    WS_CONNECT_CAP, WS_SEND_CAP, WsPayload, check_negotiated_protocol, net_entry_admits,
    validate_net_close, validate_net_connect, validate_net_send, validate_ws_close,
    validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,8}".prop_map(|s| format!("{s}.example.com"))
}

fn arb_protocol_token() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,12}"
}

proptest! {
    #[test]
    fn prop_ws_and_net_capability_constants_register_in_typed_cap_profile(
        include_optional in any::<bool>(),
    ) {
        for cap_name in [WS_CONNECT_CAP, WS_SEND_CAP, WS_CLOSE_CAP, NET_SEND_CAP, NET_CLOSE_CAP] {
            let parsed = CapName::parse(cap_name);
            prop_assert!(parsed.is_ok(), "expected {cap_name} in PROVIDER_REGISTRY");
            if let Ok(cn) = parsed {
                prop_assert_eq!(cn.as_str(), cap_name);
            }
        }

        let mut optional = Vec::new();
        if include_optional {
            optional.push(OptionalClause {
                id: "raw_net".to_owned(),
                expr: CapExpr::AllOf(vec![
                    CapExpr::atom(NET_SEND_CAP),
                    CapExpr::atom(NET_CLOSE_CAP),
                ]),
                degrade_note: Some("falls back to ws".to_owned()),
            });
        }
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom(WS_CONNECT_CAP),
                CapExpr::atom(WS_SEND_CAP),
                CapExpr::atom(WS_CLOSE_CAP),
            ]),
            optional,
        };
        let profile = TypedCapProfile::from_doc(&doc).unwrap();
        prop_assert_eq!(profile.to_doc(), doc);
        prop_assert_eq!(profile.has_optional(), include_optional);
        prop_assert!(profile.contains(CapName::parse(WS_CONNECT_CAP).unwrap()));

        // Base profile without optional clauses is always a subset of the extended profile.
        let base_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom(WS_CONNECT_CAP),
                CapExpr::atom(WS_SEND_CAP),
                CapExpr::atom(WS_CLOSE_CAP),
            ]),
            optional: Vec::new(),
        };
        let base_profile = TypedCapProfile::from_doc(&base_doc).unwrap();
        prop_assert!(base_profile.is_subset_of(&profile));
        prop_assert!(base_profile.required_names_not_in(&profile).is_empty());

        // Unknown capability name is always rejected with UnknownCapability.
        prop_assert_eq!(
            CapName::parse("ws.nonexistent"),
            Err(CapProfileError::UnknownCapability {
                name: "ws.nonexistent".to_owned()
            })
        );
    }

    #[test]
    fn prop_ws_connect_validation_defaults_bounds_and_allowlist(
        host in arb_host_label(),
        use_tls in any::<bool>(),
        proto_count in 0usize..=MAX_WS_CONNECT_PROTOCOLS,
        msg_bytes in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        use_defaults in any::<bool>(),
    ) {
        let scheme = if use_tls { "wss" } else { "ws" };
        let url = format!("{scheme}://{host}/stream");
        prop_assert_eq!(validate_ws_url(&url), Some(host.clone()));
        prop_assert!(ws_entry_admits(&host, &url));

        // Fragments and credentials are always rejected.
        let with_frag = format!("{url}#frag");
        prop_assert_eq!(validate_ws_url(&with_frag), None);
        prop_assert!(!ws_entry_admits(&host, &with_frag));

        let protocols: Vec<String> = (0..proto_count).map(|i| format!("proto-v{i}")).collect();
        let args = if use_defaults {
            json!({
                "url": url,
                "protocols": protocols,
            })
        } else {
            json!({
                "url": url,
                "protocols": protocols,
                "max_message_bytes": msg_bytes,
                "idle_timeout_ms": idle_ms,
            })
        };

        let validated = validate_ws_connect(&args).unwrap();
        prop_assert_eq!(validated.host, host);
        prop_assert_eq!(validated.protocols.len(), proto_count);
        if use_defaults {
            prop_assert_eq!(validated.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
            prop_assert_eq!(validated.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
        } else {
            prop_assert_eq!(validated.max_message_bytes, msg_bytes);
            prop_assert_eq!(validated.idle_timeout_ms, idle_ms);
        }

        // Negotiated protocol check: None always passes; any offered passes; unoffered fails.
        prop_assert_eq!(check_negotiated_protocol(&validated.protocols, None).unwrap(), None);
        if let Some(first) = validated.protocols.first() {
            prop_assert_eq!(
                check_negotiated_protocol(&validated.protocols, Some(first.as_str())).unwrap(),
                Some(first.clone())
            );
        }
        prop_assert!(check_negotiated_protocol(&validated.protocols, Some("unoffered-proto")).is_err());
    }

    #[test]
    fn prop_net_connect_and_send_close_roundtrip_and_rejections(
        host in arb_host_label(),
        port in 1u16..=65535,
        use_tcp in any::<bool>(),
        socket_id in 0u64..100_000,
        proto_token in arb_protocol_token(),
    ) {
        let proto_str = if use_tcp { "tcp" } else { "tls" };
        let args = json!({
            "host": host,
            "port": u32::from(port),
            "protocol": proto_str,
        });
        let conn = validate_net_connect(&args).unwrap();
        prop_assert_eq!(conn.host.clone(), host.clone());
        prop_assert_eq!(conn.port, port);
        prop_assert_eq!(
            conn.protocol,
            if use_tcp { NetProtocol::Tcp } else { NetProtocol::Tls }
        );

        let entry_with_port = format!("{host}:{port}");
        prop_assert!(net_entry_admits(&entry_with_port, &conn));
        // Bare host without port must not admit raw net.connect.
        prop_assert!(!net_entry_admits(&host, &conn));

        // Port 0 and unknown transport protocol are rejected.
        prop_assert!(validate_net_connect(&json!({"host": host, "port": 0})).is_err(), "condition must hold");
        prop_assert!(
            validate_net_connect(&json!({"host": host, "port": u32::from(port), "protocol": "udp"}))
                .is_err()
        , "condition must hold");

        // ws.send / net.send / ws.close / net.close contracts.
        let ws_text = validate_ws_send(&json!({"socket": socket_id, "text": proto_token})).unwrap();
        prop_assert_eq!(ws_text.socket, socket_id);
        prop_assert_eq!(ws_text.payload, WsPayload::Text(proto_token.clone()));

        // Providing both text and data or neither is rejected.
        prop_assert!(
            validate_ws_send(&json!({"socket": socket_id, "text": "a", "data": "YQ=="})).is_err()
        , "condition must hold");
        prop_assert!(validate_ws_send(&json!({"socket": socket_id})).is_err(), "condition must hold");

        let (sock, data) = validate_net_send(&json!({"socket": socket_id, "data": "aGVsbG8="})).unwrap();
        prop_assert_eq!(sock, socket_id);
        prop_assert_eq!(data, "aGVsbG8=");

        // Oversized net.send payload is rejected.
        let oversized = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
        prop_assert!(validate_net_send(&json!({"socket": socket_id, "data": oversized})).is_err(), "condition must hold");

        prop_assert_eq!(validate_ws_close(&json!({"socket": socket_id})).unwrap(), socket_id);
        prop_assert_eq!(validate_net_close(&json!({"socket": socket_id})).unwrap(), socket_id);
    }
}
